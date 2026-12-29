/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! NOVA OS: gives the style sheets of the page to inline `<svg>` elements.
//!
//! An inline `<svg>` is drawn from a serialized copy, which knows only its own attributes.
//! Here the computed values that come from the page are written in that copy, together with
//! the elements that `<use>` takes from the rest of the page.

use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use layout_api::{LayoutElement, LayoutNode};
use script::layout_dom::{ServoLayoutElement, ServoLayoutNode};
use servo_url::ServoUrl;
use style::Atom;
use style::color::AbsoluteColor;
use style::properties::ComputedValues;
use style::values::computed::{Color, SVGPaint};
use style::values::generics::svg::SVGPaintKind;
use style_traits::ToCss;
use web_atoms::{LocalName, Namespace, ns};

const PREFIX: &str = "data:image/svg+xml;base64,";

/// Properties that descendants inherit, in the order of [`inherited`].
const INHERITED: [&str; 12] = [
    "fill",
    "stroke",
    "fill-opacity",
    "fill-rule",
    "stroke-opacity",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dasharray",
    "stroke-dashoffset",
    "visibility",
];

/// Attributes that describe a shape, for the elements copied for `<use>`.
const SHAPE: [&str; 50] = [
    "id",
    "viewBox",
    "preserveAspectRatio",
    "d",
    "x",
    "y",
    "width",
    "height",
    "cx",
    "cy",
    "r",
    "rx",
    "ry",
    "x1",
    "y1",
    "x2",
    "y2",
    "points",
    "transform",
    "style",
    "fill",
    "fill-rule",
    "fill-opacity",
    "clip-rule",
    "clip-path",
    "mask",
    "stroke",
    "stroke-width",
    "stroke-opacity",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dasharray",
    "stroke-dashoffset",
    "opacity",
    "offset",
    "stop-color",
    "stop-opacity",
    "gradientUnits",
    "gradientTransform",
    "fx",
    "fy",
    "spreadMethod",
    "clipPathUnits",
    "maskUnits",
    "maskContentUnits",
    "patternUnits",
    "patternTransform",
    "color",
    "display",
];

/// The longest text copied for `<use>`, and the deepest element.
const LONGEST_COPY: usize = 256 * 1024;
const DEEPEST_COPY: usize = 64;

/// The declarations to add to an element of the copy, in document order.
struct Styled {
    name: LocalName,
    style: String,
}

/// The source of an `<svg>` element with the styles of the page, or the given one
/// when the page does not change it.
pub(crate) fn styled_source(node: ServoLayoutNode<'_>, source: ServoUrl) -> ServoUrl {
    let Some(element) = node.as_element() else {
        return source;
    };
    let mut styled = Vec::new();
    let initial = [
        "#000000", "none", "1", "nonzero", "1", "1px", "butt", "miter", "4", "none", "0px",
        "visible",
    ]
    .map(String::from);
    let mut comes_from_page = false;
    collect(node, element, &initial, &mut styled, &mut comes_from_page);
    let size = own_size(element);
    let mut names = Vec::new();
    find_uses(node, &mut names);
    // Without these changes the copy that already exists is right.
    let has_names = has_repeated_names(node, element);
    if !comes_from_page && size.is_none() && names.is_empty() && !has_names {
        return source;
    }

    source
        .as_str()
        .strip_prefix(PREFIX)
        .and_then(|encoded| STANDARD.decode(encoded).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|xml| match comes_from_page {
            true => write_styles(&xml, &styled),
            false => Some(xml),
        })
        .and_then(|xml| {
            let xml = match has_names {
                true => remove_repeated_names(&xml)?,
                false => xml,
            };
            finish(xml, size, &copy_used(node, &names))
        })
        .and_then(|xml| ServoUrl::parse(&format!("{PREFIX}{}", STANDARD.encode(xml))).ok())
        .unwrap_or(source)
}

/// The size given by the page to an `<svg>` without a `viewBox`, whose units are then pixels.
fn own_size(element: ServoLayoutElement<'_>) -> Option<(f32, f32)> {
    if element
        .attribute_as_str(&ns!(), &LocalName::from("viewBox"))
        .is_some()
    {
        return None;
    }
    let data = element.style_data()?.element_data.borrow();
    let position = data.styles.get_primary()?.get_position();
    let length = |size: &style::values::computed::Size| match size {
        style::values::computed::Size::LengthPercentage(value) => value.0.to_length(),
        _ => None,
    };
    let size = (
        length(&position.width)?.px(),
        length(&position.height)?.px(),
    );
    (size.0 > 0.0 && size.1 > 0.0).then_some(size)
}

/// The identifiers in the old `xlink:href` attributes: the copy already has the elements of the
/// others.
fn find_uses(node: ServoLayoutNode<'_>, names: &mut Vec<String>) {
    for child in node.dom_children() {
        if let Some(element) = child.as_element() {
            if element.local_name() == &LocalName::from("use")
                && let Some(name) = element
                    .attribute_as_str(&ns!(xlink), &LocalName::from("href"))
                    .and_then(|address| address.strip_prefix('#'))
                && !names.iter().any(|known| known == name)
            {
                names.push(name.to_owned());
            }
            find_uses(child, names);
        }
    }
}

/// The elements with these identifiers, from the rest of the page.
fn copy_used(node: ServoLayoutNode<'_>, names: &[String]) -> String {
    let mut copy = String::new();
    if names.is_empty() {
        return copy;
    }
    let mut root = node;
    // Only attributes and children are read, which do not change during layout.
    #[expect(unsafe_code)]
    while let Some(parent) = unsafe { root.dangerous_dom_parent() } {
        root = parent;
    }
    let mut nodes = vec![root];
    while let Some(current) = nodes.pop() {
        if current == node {
            continue;
        }
        if let Some(element) = current.as_element()
            && let Some(id) = element.attribute_as_str(&ns!(), &LocalName::from("id"))
            && names.iter().any(|name| name == id)
        {
            write_copy(&mut copy, current, element, 0);
        }
        nodes.extend(current.dom_children());
    }
    copy
}

fn write_copy(
    copy: &mut String,
    node: ServoLayoutNode<'_>,
    element: ServoLayoutElement<'_>,
    depth: usize,
) {
    let name = element.local_name();
    if depth > DEEPEST_COPY || copy.len() > LONGEST_COPY || !is_name(name) {
        return;
    }
    let _ = write!(copy, "<{name}");
    for attribute in SHAPE {
        if let Some(value) = element.attribute_as_str(&ns!(), &LocalName::from(attribute)) {
            let _ = write!(copy, " {attribute}=\"{}\"", escape(value));
        }
    }
    copy.push('>');
    for child in node.dom_children() {
        if let Some(element) = child.as_element() {
            write_copy(copy, child, element, depth + 1);
        }
    }
    let _ = write!(copy, "</{name}>");
}

fn is_name(name: &str) -> bool {
    name.starts_with(|letter: char| letter.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for letter in value.chars() {
        match letter {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '"' => escaped.push_str("&quot;"),
            letter if letter.is_control() => escaped.push(' '),
            letter => escaped.push(letter),
        }
    }
    escaped
}

/// Keeps one attribute for each name. The copy loses the prefixes: `xmlns` is there twice, and
/// `href` too when an element also has the old `xlink:href`. Such a copy would be refused.
fn remove_repeated_names(xml: &str) -> Option<String> {
    let mut result = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find('<') {
        let (text, tag) = rest.split_at(start);
        result.push_str(text);
        let is_comment = tag.starts_with("<!--");
        let end = match is_comment {
            true => tag.find("-->")? + 3,
            false => tag_end(tag)?,
        };
        let (tag, after) = tag.split_at(end);
        rest = after;
        let mut names: Vec<&str> = Vec::new();
        let mut left = tag;
        while !is_comment
            && let Some(start) = left.find(' ')
            && let Some(length) = left[start..].find("=\"")
        {
            let value = start + length + 2;
            let end = value + left[value..].find('"')? + 1;
            let name = &left[start + 1..start + length];
            result.push_str(&left[..start]);
            if !names.contains(&name) {
                names.push(name);
                let prefix = if name == "xlink" { " xmlns:" } else { " " };
                result.push_str(prefix);
                result.push_str(&left[start + 1..end]);
            }
            left = &left[end..];
        }
        result.push_str(left);
    }
    result.push_str(rest);
    Some(result)
}

/// Some element of the copy has an attribute twice, see [`remove_repeated_names`].
fn has_repeated_names(node: ServoLayoutNode<'_>, element: ServoLayoutElement<'_>) -> bool {
    let has = |space: Namespace, name| {
        element
            .attribute_as_str(&space, &LocalName::from(name))
            .is_some()
    };
    has(ns!(xmlns), "xmlns")
        || has(ns!(xmlns), "xlink")
        || has(ns!(), "href") && has(ns!(xlink), "href")
        || node.dom_children().any(|child| {
            child
                .as_element()
                .is_some_and(|element| has_repeated_names(child, element))
        })
}

/// Adds the size to the root element, and the elements used by it.
fn finish(mut xml: String, size: Option<(f32, f32)>, used: &str) -> Option<String> {
    if !used.is_empty() {
        let end = xml.rfind("</")?;
        xml.insert_str(end, used);
    }
    let Some(size) = size else {
        return Some(xml);
    };
    for (name, value) in [("width", size.0), ("height", size.1)] {
        let end = tag_end(&xml)?;
        let attribute = format!(" {name}=\"");
        match attribute_start(&xml[..end], &attribute) {
            Some(start) => {
                let end = start + xml[start..].find('"')?;
                xml.replace_range(start..end, &value.to_string());
            }
            None => xml.insert_str(end - 1, &format!("{attribute}{value}\"")),
        }
    }
    Some(xml)
}

fn collect(
    node: ServoLayoutNode<'_>,
    element: ServoLayoutElement<'_>,
    parent: &[String; 12],
    styled: &mut Vec<Styled>,
    comes_from_page: &mut bool,
) {
    // Elements inside a subtree that is not displayed have no style of their own.
    let style = element.style_data().and_then(|data| {
        data.element_data
            .borrow()
            .styles
            .get_primary()
            .map(|style| style.clone())
    });
    let attribute = |name: &str| element.attribute_as_str(&ns!(), &LocalName::from(name));

    let mut declarations = String::new();
    let mut values = parent.clone();
    if let Some(style) = &style {
        values = inherited(style, parent);
        for ((name, value), parent) in INHERITED.iter().zip(&values).zip(parent) {
            let attribute = attribute(name);
            // Servo does not read variables in attributes. A rule of the page wins over them.
            let variable = attribute.and_then(|text| resolve_variable(style, text));
            if value == parent
                && let Some(variable) = variable
            {
                // Descendants find it in the copy.
                let _ = write!(declarations, ";{name}:{variable}");
                *comes_from_page = true;
                continue;
            }
            if value == parent && attribute.is_none() {
                continue;
            }
            let _ = write!(declarations, ";{name}:{value}");
            *comes_from_page |= attribute.is_none_or(|attribute| differs(attribute, value));
        }
        if **element.local_name() == *"stop" {
            let svg = style.get_svg();
            let mut color = color(&svg.stop_color, &style.get_inherited_text().color);
            if color == "#000000"
                && let Some(variable) =
                    attribute("stop-color").and_then(|text| resolve_variable(style, text))
            {
                color = variable;
            }
            // The attributes are not part of the style: they win over the initial values.
            if color != "#000000" {
                let _ = write!(declarations, ";stop-color:{color}");
                *comes_from_page |= attribute("stop-color") != Some(&color);
            }
            if svg.stop_opacity != 1.0 {
                let _ = write!(declarations, ";stop-opacity:{}", svg.stop_opacity);
                *comes_from_page = true;
            }
        }
        if style.get_box().display.is_none() {
            declarations.push_str(";display:none");
            *comes_from_page |= attribute("display").is_none();
        }
        let opacity = style.get_effects().opacity;
        if opacity != 1.0 {
            // The opacity of the whole image is applied when it is displayed.
            let opacity = if styled.is_empty() { 1.0 } else { opacity };
            let _ = write!(declarations, ";opacity:{opacity}");
            *comes_from_page |= styled.is_empty() || attribute("opacity").is_none();
        }
    }
    styled.push(Styled {
        name: element.local_name().clone(),
        style: declarations,
    });

    for child in node.dom_children() {
        if let Some(element) = child.as_element() {
            collect(child, element, &values, styled, comes_from_page);
        }
    }
}

/// Whether the value of an attribute that is easy to compare was replaced by the page.
fn differs(attribute: &str, value: &str) -> bool {
    let attribute = attribute.trim();
    if attribute.eq_ignore_ascii_case("currentcolor") {
        // The copy has no color of its own: it would be black.
        return value != "#000000";
    }
    if attribute == "none" || value == "none" {
        return attribute != value;
    }
    let Some(digits) = attribute.strip_prefix('#') else {
        return attribute.starts_with("var(");
    };
    let long = match digits.len() {
        3 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        _ => digits.to_string(),
    };
    long.len() == 6 && !value[1..].eq_ignore_ascii_case(&long)
}

/// The value of an attribute like `var(--name, other)`.
fn resolve_variable(style: &ComputedValues, text: &str) -> Option<String> {
    let mut text = text.trim();
    while let Some(inner) = text
        .strip_prefix("var(")
        .and_then(|inner| inner.strip_suffix(')'))
    {
        let (name, other) = match inner.split_once(',') {
            Some((name, other)) => (name, Some(other)),
            None => (inner, None),
        };
        let name = Atom::from(name.trim().strip_prefix("--")?);
        if let Some(value) = style.custom_properties().get_for_cssom(&name) {
            return simple_value(value.to_variable_value().css_text());
        }
        text = other?.trim();
        if !text.starts_with("var(") {
            return simple_value(text);
        }
    }
    None
}

/// A color or a number, which cannot end the attribute or the declaration where it is written.
fn simple_value(text: &str) -> Option<String> {
    let text = text.trim();
    let is_simple = |letter: char| letter.is_ascii_alphanumeric() || "#(),.%/ -".contains(letter);
    (!text.is_empty() && text.len() <= 100 && text.chars().all(is_simple)).then(|| text.into())
}

fn inherited(style: &ComputedValues, parent: &[String; 12]) -> [String; 12] {
    let color = style.get_inherited_text().color;
    let svg = style.get_inherited_svg();
    [
        paint(&svg.fill, &color).unwrap_or_else(|| parent[0].clone()),
        paint(&svg.stroke, &color).unwrap_or_else(|| parent[1].clone()),
        svg.fill_opacity.to_css_string(),
        svg.fill_rule.to_css_string(),
        svg.stroke_opacity.to_css_string(),
        svg.stroke_width.to_css_string(),
        svg.stroke_linecap.to_css_string(),
        svg.stroke_linejoin.to_css_string(),
        svg.stroke_miterlimit.to_css_string(),
        svg.stroke_dasharray.to_css_string(),
        svg.stroke_dashoffset.to_css_string(),
        style.get_inherited_box().visibility.to_css_string(),
    ]
}

fn color(color: &Color, current_color: &AbsoluteColor) -> String {
    let color = color.resolve_to_absolute(current_color).into_srgb_legacy();
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    let [red, green, blue] = [color.components.0, color.components.1, color.components.2].map(byte);
    if color.alpha >= 1.0 {
        format!("#{red:02x}{green:02x}{blue:02x}")
    } else {
        format!("rgba({red},{green},{blue},{})", color.alpha)
    }
}

fn paint(paint: &SVGPaint, current_color: &AbsoluteColor) -> Option<String> {
    match &paint.kind {
        SVGPaintKind::None => Some("none".into()),
        SVGPaintKind::Color(value) => Some(color(value, current_color)),
        // Gradients and patterns are looked up inside the copy.
        SVGPaintKind::PaintServer(url) => {
            let url = url.to_css_string();
            let (_, fragment) = url.trim_end_matches(['"', ')']).rsplit_once('#')?;
            fragment
                .chars()
                .all(|letter| letter.is_alphanumeric() || "-_.:".contains(letter))
                .then(|| format!("url(#{fragment})"))
        }
        SVGPaintKind::ContextFill | SVGPaintKind::ContextStroke => None,
    }
}

/// Adds the declarations to the start tags, or `None` if the elements are not the expected ones.
fn write_styles(xml: &str, styled: &[Styled]) -> Option<String> {
    let mut result = String::with_capacity(xml.len() * 2);
    let mut rest = xml;
    let mut styled = styled.iter();
    while let Some(start) = rest.find('<') {
        result.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = if rest.starts_with("<!--") {
            rest.find("-->")? + 3
        } else if rest.starts_with("<?") {
            rest.find("?>")? + 2
        } else if rest.starts_with("</") {
            rest.find('>')? + 1
        } else {
            tag_end(rest)?
        };
        let (tag, after) = rest.split_at(end);
        rest = after;
        // After the elements of the document come those copied for `<use>`.
        match (tag.as_bytes()[1], styled.as_slice()) {
            (b'!' | b'?' | b'/', _) | (_, []) => result.push_str(tag),
            (_, [_, ..]) => {
                let element = styled.next()?;
                add_style(&mut result, tag, element)?;
            }
        }
    }
    result.push_str(rest);
    styled.as_slice().is_empty().then_some(result)
}

/// The length of a start tag. Its attributes are always between double quotes.
fn tag_end(tag: &str) -> Option<usize> {
    let mut is_quoted = false;
    tag.bytes()
        .position(|byte| {
            is_quoted ^= byte == b'"';
            byte == b'>' && !is_quoted
        })
        .map(|position| position + 1)
}

fn add_style(result: &mut String, tag: &str, element: &Styled) -> Option<()> {
    let name = tag[1..].split([' ', '>']).next()?;
    if name.rsplit(':').next()? != &*element.name {
        return None;
    }
    if element.style.is_empty() {
        result.push_str(tag);
        return Some(());
    }
    // The declarations contain only values written above: no quotes or markup.
    const STYLE: &str = " style=\"";
    if let Some(start) = attribute_start(tag, STYLE) {
        let end = start + tag[start..].find('"')?;
        result.push_str(&tag[..end]);
        result.push_str(&element.style);
        result.push_str(&tag[end..]);
    } else {
        let (open, close) = tag.split_at(tag.len() - 1);
        result.push_str(open);
        result.push_str(STYLE);
        result.push_str(&element.style[1..]);
        result.push('"');
        result.push_str(close);
    }
    Some(())
}

/// Where the value of an attribute starts, ignoring the text of the other attributes.
fn attribute_start(tag: &str, attribute: &str) -> Option<usize> {
    let mut is_quoted = false;
    tag.bytes().enumerate().find_map(|(position, byte)| {
        is_quoted ^= byte == b'"';
        (byte == b' ' && !is_quoted && tag.as_bytes()[position..].starts_with(attribute.as_bytes()))
            .then_some(position + attribute.len())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styled(name: &str, style: &str) -> Styled {
        Styled {
            name: LocalName::from(name),
            style: style.into(),
        }
    }

    #[test]
    fn styles_are_added_to_the_right_elements() {
        let xml = "<svg xmlns=\"x\"><!-- <a> --><g style=\"fill:red\" d=\"a>b style=\"><path></path>\
                   </g>testo</svg>";
        let elements = [
            styled("svg", ";fill:none"),
            styled("g", ";stroke:#010203"),
            styled("path", ""),
        ];
        assert_eq!(
            write_styles(xml, &elements).unwrap(),
            "<svg xmlns=\"x\" style=\"fill:none\"><!-- <a> --><g style=\"fill:red;stroke:#010203\" \
             d=\"a>b style=\"><path></path></g>testo</svg>"
        );
    }

    #[test]
    fn elements_copied_for_use_are_kept() {
        let xml = "<svg><use></use><symbol></symbol></svg>";
        let elements = [styled("svg", ";fill:none"), styled("use", "")];
        assert_eq!(
            write_styles(xml, &elements).unwrap(),
            "<svg style=\"fill:none\"><use></use><symbol></symbol></svg>"
        );
    }

    #[test]
    fn only_simple_values_come_from_variables() {
        assert_eq!(
            simple_value(" rgb(1 2 3 / 50%) ").unwrap(),
            "rgb(1 2 3 / 50%)"
        );
        for text in ["", "red;fill:blue", "\"", "a&b", "<"] {
            assert_eq!(simple_value(text), None);
        }
    }

    #[test]
    fn repeated_names_are_removed() {
        let names = "xmlns=\"http://www.w3.org/2000/svg\"";
        let xml =
            format!("<svg {names} {names} xlink=\"y\" role=\"img\"><path {names}></path></svg>");
        assert_eq!(
            remove_repeated_names(&xml).unwrap(),
            format!("<svg {names} xmlns:xlink=\"y\" role=\"img\"><path {names}></path></svg>")
        );
        let old =
            "<svg><!-- a=\"b c=\" --><use x=\"1 x=\" href=\"#a\" href=\"#a\"></use> a b</svg>";
        assert_eq!(
            remove_repeated_names(old).unwrap(),
            "<svg><!-- a=\"b c=\" --><use x=\"1 x=\" href=\"#a\"></use> a b</svg>"
        );
        let once = format!("<svg {names}></svg>");
        assert_eq!(remove_repeated_names(&once).unwrap(), once);
    }

    #[test]
    fn size_and_used_elements_are_added() {
        assert_eq!(
            finish(
                "<svg width=\"1em\"><use></use></svg>".into(),
                Some((24.0, 16.5)),
                "<symbol></symbol>"
            )
            .unwrap(),
            "<svg width=\"24\" height=\"16.5\"><use></use><symbol></symbol></svg>"
        );
        assert_eq!(
            finish("<svg></svg>".into(), None, "").unwrap(),
            "<svg></svg>"
        );
    }

    #[test]
    fn copied_text_cannot_add_markup() {
        assert_eq!(escape("a\"><b&\n"), "a&quot;>&lt;b&amp; ");
        assert!(is_name("linearGradient") && !is_name("a b") && !is_name("") && !is_name("x:y"));
    }

    #[test]
    fn other_elements_are_refused() {
        assert!(
            write_styles(
                "<svg><g></g></svg>",
                &[styled("svg", ""), styled("path", "")]
            )
            .is_none()
        );
        assert!(write_styles("<svg></svg>", &[styled("svg", ""), styled("path", "")]).is_none());
    }

    #[test]
    fn attributes_replaced_by_the_page_are_recognized() {
        assert!(!differs("#F00", "#ff0000"));
        assert!(differs("#f00", "#00ff00"));
        assert!(differs("currentColor", "#ffffff"));
        assert!(!differs("currentColor", "#000000"));
        assert!(differs("none", "#000000"));
        assert!(!differs("red", "#ff0000"));
        assert!(differs("#ff0000", "rgba(0,0,0,0.5)"));
    }
}

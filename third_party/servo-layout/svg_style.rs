/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! NOVA OS: gives the style sheets of the page to inline `<svg>` elements.
//!
//! An inline `<svg>` is drawn from a serialized copy, which knows only its own attributes.
//! Here the computed values that come from the page are written in that copy.

use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use layout_api::{LayoutElement, LayoutNode};
use script::layout_dom::{ServoLayoutElement, ServoLayoutNode};
use servo_url::ServoUrl;
use style::color::AbsoluteColor;
use style::properties::ComputedValues;
use style::values::computed::SVGPaint;
use style::values::generics::svg::SVGPaintKind;
use style_traits::ToCss;
use web_atoms::{LocalName, ns};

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
    if !comes_from_page {
        return source;
    }

    source
        .as_str()
        .strip_prefix(PREFIX)
        .and_then(|encoded| STANDARD.decode(encoded).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|xml| write_styles(&xml, &styled))
        .and_then(|xml| ServoUrl::parse(&format!("{PREFIX}{}", STANDARD.encode(xml))).ok())
        .unwrap_or(source)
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
    let has_style = attribute("style").is_some();

    let mut declarations = String::new();
    let mut values = parent.clone();
    if let Some(style) = &style {
        values = inherited(style, parent);
        for ((name, value), parent) in INHERITED.iter().zip(&values).zip(parent) {
            let attribute = attribute(name);
            if value == parent && attribute.is_none() {
                continue;
            }
            let _ = write!(declarations, ";{name}:{value}");
            *comes_from_page |= !has_style
                && match attribute {
                    None => true,
                    Some(attribute) => differs(attribute, value),
                };
        }
        if style.get_box().display.is_none() {
            declarations.push_str(";display:none");
            *comes_from_page |= attribute("display").is_none() && !has_style;
        }
        let opacity = style.get_effects().opacity;
        if opacity != 1.0 {
            // The opacity of the whole image is applied when it is displayed.
            let opacity = if styled.is_empty() { 1.0 } else { opacity };
            let _ = write!(declarations, ";opacity:{opacity}");
            *comes_from_page |= styled.is_empty() || (attribute("opacity").is_none() && !has_style);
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
        return false;
    };
    let long = match digits.len() {
        3 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        _ => digits.to_string(),
    };
    long.len() == 6 && !value[1..].eq_ignore_ascii_case(&long)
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

fn paint(paint: &SVGPaint, current_color: &AbsoluteColor) -> Option<String> {
    match &paint.kind {
        SVGPaintKind::None => Some("none".into()),
        SVGPaintKind::Color(color) => {
            let color = color.resolve_to_absolute(current_color).into_srgb_legacy();
            let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
            let [red, green, blue] = [color.components.0, color.components.1, color.components.2]
                .map(byte);
            Some(if color.alpha >= 1.0 {
                format!("#{red:02x}{green:02x}{blue:02x}")
            } else {
                format!("rgba({red},{green},{blue},{})", color.alpha)
            })
        },
        // Gradients and patterns are looked up inside the copy.
        SVGPaintKind::PaintServer(url) => {
            let url = url.to_css_string();
            let (_, fragment) = url.trim_end_matches(['"', ')']).rsplit_once('#')?;
            fragment
                .chars()
                .all(|letter| letter.is_alphanumeric() || "-_.:".contains(letter))
                .then(|| format!("url(#{fragment})"))
        },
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
            },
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
    fn other_elements_are_refused() {
        assert!(write_styles("<svg><g></g></svg>", &[styled("svg", ""), styled("path", "")]).is_none());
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

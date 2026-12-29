/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! NOVA OS: the values of CSS counters and of numbered lists.
//!
//! The document is visited once, the first time that a layout needs a number.
//! <https://drafts.csswg.org/css-lists-3/#auto-numbering>

use std::collections::HashMap;

use layout_api::{LayoutElement, LayoutNode};
use script::layout_dom::ServoLayoutNode;
use style::dom::OpaqueNode;
use style::properties::ComputedValues;
use style::selector_parser::PseudoElement;
use style::values::CustomIdent;
use style::values::generics::counters::{Content, ContentItem};
use web_atoms::{LocalName, ns};

/// The deepest element that is visited.
const DEEPEST: usize = 2048;

/// A box that can show counters.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum Place {
    Marker,
    Before,
    After,
}

/// Counters visible from a box, the innermost last.
type Visible = Vec<(CustomIdent, i32)>;

#[derive(Default)]
pub(crate) struct Counters(HashMap<(OpaqueNode, Place), Visible>);

impl Counters {
    pub(crate) fn of_document(node: ServoLayoutNode<'_>) -> Self {
        let mut root = node;
        // Only what does not change during box construction is read.
        #[expect(unsafe_code)]
        while let Some(parent) = unsafe { root.dangerous_flat_tree_parent() } {
            root = parent;
        }
        let mut visit = Visit::default();
        visit.children(root, 0);
        visit.found
    }

    /// The values of a counter, the innermost last. A counter that does not exist is zero.
    pub(crate) fn values(&self, node: ServoLayoutNode<'_>, name: &CustomIdent) -> Vec<i32> {
        let place = match node.pseudo_element_chain().innermost() {
            Some(PseudoElement::Before) => Place::Before,
            Some(PseudoElement::After) => Place::After,
            _ => Place::Marker,
        };
        let visible = self.0.get(&(node.opaque(), place));
        let values: Vec<_> = visible
            .into_iter()
            .flatten()
            .filter(|(counter, _)| counter == name)
            .map(|(_, value)| *value)
            .collect();
        match values.is_empty() {
            true => vec![0],
            false => values,
        }
    }
}

pub(crate) fn list_item() -> CustomIdent {
    CustomIdent("list-item".into())
}

#[derive(Default)]
struct Visit {
    scopes: Scopes,
    found: Counters,
}

impl Visit {
    fn children(&mut self, node: ServoLayoutNode<'_>, depth: usize) {
        if depth > DEEPEST {
            return;
        }
        for child in node.flat_tree_children() {
            self.element(child, depth);
        }
    }

    fn element(&mut self, node: ServoLayoutNode<'_>, depth: usize) {
        let Some(element) = node.as_element() else {
            return;
        };
        // Without a style it is not displayed.
        let Some(data) = element.style_data() else {
            return;
        };
        let (style, before, after) = {
            let data = data.element_data.borrow();
            let Some(style) = data.styles.get_primary() else {
                return;
            };
            (
                style.clone(),
                data.styles.pseudos.get(&PseudoElement::Before).cloned(),
                data.styles.pseudos.get(&PseudoElement::After).cloned(),
            )
        };
        if style.get_box().display.is_none() {
            return;
        }

        let name = element.local_name();
        let number = |name: &str| {
            element
                .attribute_as_str(&ns!(), &LocalName::from(name))
                .and_then(|value| value.trim().parse::<i32>().ok())
        };
        let is_list = ["ol", "ul", "menu"].contains(&&**name);
        if is_list {
            let is_reversed = &**name == "ol"
                && element
                    .attribute_as_str(&ns!(), &LocalName::from("reversed"))
                    .is_some();
            let start = number("start").filter(|_| &**name == "ol");
            let start = start.unwrap_or_else(|| match is_reversed {
                true => count_items(node),
                false => 1,
            });
            let step = if is_reversed { -1 } else { 1 };
            self.scopes.reset(&list_item(), start.saturating_sub(step));
        }
        if style.get_box().display.is_list_item() {
            match number("value").filter(|_| &**name == "li") {
                Some(value) => self.scopes.set(&list_item(), value),
                None => self.scopes.add(&list_item(), list_step(node)),
            }
        }
        self.scopes.apply(&style);
        if style.get_box().display.is_list_item() {
            let visible = self.scopes.visible.clone();
            self.found.0.insert((node.opaque(), Place::Marker), visible);
        }

        let outside = self.scopes.enter();
        self.pseudo(node, before.as_deref(), Place::Before);
        self.children(node, depth + 1);
        self.pseudo(node, after.as_deref(), Place::After);
        self.scopes.leave(outside);
    }

    fn pseudo(&mut self, node: ServoLayoutNode<'_>, style: Option<&ComputedValues>, place: Place) {
        let Some(style) = style else {
            return;
        };
        let Content::Items(content) = &style.get_counters().content else {
            return;
        };
        self.scopes.apply(style);
        let is_counter =
            |item: &_| matches!(item, ContentItem::Counter(..) | ContentItem::Counters(..));
        if content.items.iter().any(is_counter) {
            let visible = self.scopes.visible.clone();
            self.found.0.insert((node.opaque(), place), visible);
        }
    }
}

fn is_item(node: ServoLayoutNode<'_>) -> bool {
    node.as_element()
        .is_some_and(|element| &**element.local_name() == "li")
}

fn count_items(list: ServoLayoutNode<'_>) -> i32 {
    list.dom_children().filter(|child| is_item(*child)).count() as i32
}

/// How much the number changes from the previous element of the same list.
fn list_step(item: ServoLayoutNode<'_>) -> i32 {
    // Only attributes are read.
    #[expect(unsafe_code)]
    let list = unsafe { item.dangerous_dom_parent() }.and_then(|list| list.as_element());
    let is_reversed = list.is_some_and(|list| {
        &**list.local_name() == "ol"
            && list
                .attribute_as_str(&ns!(), &LocalName::from("reversed"))
                .is_some()
    });
    if is_reversed { -1 } else { 1 }
}

/// The counters that exist at a point of the document.
#[derive(Default)]
struct Scopes {
    visible: Visible,
    /// Those before belong to the ancestors.
    own: usize,
}

impl Scopes {
    fn apply(&mut self, style: &ComputedValues) {
        let counters = style.get_counters();
        for pair in counters.counter_reset.iter() {
            // The initial value of `reversed()` without a number is not calculated.
            let value = if pair.value == i32::MIN {
                0
            } else {
                pair.value
            };
            self.reset(&pair.name, value);
        }
        for pair in counters.counter_increment.iter() {
            self.add(&pair.name, pair.value);
        }
        for pair in counters.counter_set.iter() {
            self.set(&pair.name, pair.value);
        }
    }

    /// A new counter, which replaces the one of a previous sibling.
    fn reset(&mut self, name: &CustomIdent, value: i32) {
        let mut siblings = self.visible[self.own..].iter_mut();
        match siblings.find(|(counter, _)| counter == name) {
            Some(counter) => counter.1 = value,
            None => self.visible.push((name.clone(), value)),
        }
    }

    fn innermost(&mut self, name: &CustomIdent) -> &mut i32 {
        let place = self
            .visible
            .iter()
            .rposition(|(counter, _)| counter == name)
            .unwrap_or_else(|| {
                self.visible.push((name.clone(), 0));
                self.visible.len() - 1
            });
        &mut self.visible[place].1
    }

    fn add(&mut self, name: &CustomIdent, value: i32) {
        let counter = self.innermost(name);
        *counter = counter.saturating_add(value);
    }

    fn set(&mut self, name: &CustomIdent, value: i32) {
        *self.innermost(name) = value;
    }

    fn enter(&mut self) -> usize {
        std::mem::replace(&mut self.own, self.visible.len())
    }

    fn leave(&mut self, outside: usize) {
        self.visible.truncate(self.own);
        self.own = outside;
    }
}

/// Digits of the numeric styles, from zero.
fn zero(name: &str) -> Option<char> {
    Some(match name {
        "arabic-indic" => '\u{660}',
        "bengali" => '\u{9E6}',
        "cambodian" | "khmer" => '\u{17E0}',
        "devanagari" => '\u{966}',
        "gujarati" => '\u{AE6}',
        "gurmukhi" => '\u{A66}',
        "kannada" => '\u{CE6}',
        "lao" => '\u{ED0}',
        "malayalam" => '\u{D66}',
        "mongolian" => '\u{1810}',
        "myanmar" => '\u{1040}',
        "oriya" => '\u{B66}',
        "persian" => '\u{6F0}',
        "tamil" => '\u{BE6}',
        "telugu" => '\u{C66}',
        "thai" => '\u{E50}',
        "tibetan" => '\u{F20}',
        _ => return None,
    })
}

/// A number in a style, or in decimal when the style is not known or cannot write it.
pub(crate) fn write_number(name: &str, value: i32) -> String {
    let letters = |letters: &str| alphabetic(&letters.chars().collect::<Vec<_>>(), value);
    let written = match name {
        "decimal-leading-zero" if value < 0 => Some(format!("-{:02}", value.unsigned_abs())),
        "decimal-leading-zero" => Some(format!("{value:02}")),
        "lower-alpha" | "lower-latin" => letters("abcdefghijklmnopqrstuvwxyz"),
        "upper-alpha" | "upper-latin" => letters("ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        "lower-greek" => letters("αβγδεζηθικλμνξοπρστυφχψω"),
        "lower-roman" => roman(value).map(|number| number.to_lowercase()),
        "upper-roman" => roman(value),
        _ => zero(name).map(|zero| {
            let digits = value.to_string();
            digits
                .chars()
                .map(|digit| match digit.to_digit(10) {
                    Some(digit) => char::from_u32(zero as u32 + digit).unwrap_or('?'),
                    None => digit,
                })
                .collect()
        }),
    };
    written.unwrap_or_else(|| value.to_string())
}

fn alphabetic(letters: &[char], value: i32) -> Option<String> {
    let mut left = usize::try_from(value).ok().filter(|value| *value > 0)?;
    let mut written = Vec::new();
    while left > 0 {
        left -= 1;
        written.push(letters[left % letters.len()]);
        left /= letters.len();
    }
    Some(written.into_iter().rev().collect())
}

fn roman(value: i32) -> Option<String> {
    const PARTS: [(i32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    if !(1..4000).contains(&value) {
        return None;
    }
    let mut left = value;
    let mut written = String::new();
    for (part, letters) in PARTS {
        while left >= part {
            left -= part;
            written.push_str(letters);
        }
    }
    Some(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_in_each_style() {
        for (style, value, expected) in [
            ("decimal", 12, "12"),
            ("decimal-leading-zero", 7, "07"),
            ("decimal-leading-zero", -7, "-07"),
            ("lower-alpha", 1, "a"),
            ("lower-alpha", 28, "ab"),
            ("upper-latin", 26, "Z"),
            ("upper-latin", 702, "ZZ"),
            ("lower-alpha", 0, "0"),
            ("lower-roman", 14, "xiv"),
            ("upper-roman", 3999, "MMMCMXCIX"),
            ("upper-roman", 4000, "4000"),
            ("devanagari", 10, "\u{967}\u{966}"),
            ("sconosciuto", -3, "-3"),
        ] {
            assert_eq!(write_number(style, value), expected, "{style} {value}");
        }
    }

    #[test]
    fn counters_follow_the_structure_of_the_document() {
        let name = CustomIdent("k".into());
        let mut scopes = Scopes::default();
        scopes.reset(&name, 0);
        scopes.add(&name, 1);
        let outside = scopes.enter();
        scopes.reset(&name, 5);
        scopes.add(&name, 1);
        let values: Vec<_> = scopes.visible.iter().map(|counter| counter.1).collect();
        assert_eq!(values, [1, 6]);
        // A sibling restarts, without another level.
        scopes.reset(&name, 0);
        assert_eq!(scopes.visible.len(), 2);
        scopes.leave(outside);
        scopes.add(&name, 1);
        assert_eq!(scopes.visible.len(), 1);
        assert_eq!(scopes.visible[0].1, 2);
        // Without a reset, the counter starts at the first element that increases it.
        scopes.add(&CustomIdent("altro".into()), 3);
        assert_eq!(scopes.visible[1].1, 3);
    }
}

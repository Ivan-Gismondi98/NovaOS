/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! NOVA OS: styles that depend on what an element contains (`:has()`).
//!
//! The style system records which elements anchor such a selector, but Servo does not
//! restyle them when only a class, an attribute or a state changes further down.

use selectors::matching::ElementSelectorFlags;
use style::dom::TElement;
use style::invalidation::element::restyle_hints::RestyleHint;

/// Restyles the elements whose `:has()` may see the given one, with their contents.
pub(crate) fn restyle_anchors<E: TElement>(changed: E) {
    let restyle = |element: &E| {
        if is_anchor(element) &&
            let Some(mut data) = element.mutate_data()
        {
            data.hint.insert(RestyleHint::restyle_subtree());
        }
    };
    let mut current = Some(changed);
    while let Some(element) = current {
        if element
            .relative_selector_search_direction()
            .contains(ElementSelectorFlags::RELATIVE_SELECTOR_SEARCH_DIRECTION_SIBLING)
        {
            let mut sibling = element.prev_sibling_element();
            while let Some(element) = sibling {
                restyle(&element);
                sibling = element.prev_sibling_element();
            }
        }
        restyle(&element);
        current = element.traversal_parent();
    }
}

fn is_anchor<E: TElement>(element: &E) -> bool {
    element.has_selector_flags(ElementSelectorFlags::ANCHORS_RELATIVE_SELECTOR) ||
        element.has_selector_flags(ElementSelectorFlags::ANCHORS_RELATIVE_SELECTOR_NON_SUBJECT)
}

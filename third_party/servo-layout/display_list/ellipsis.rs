/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! NOVA OS: the three dots after a text that does not fit (`text-overflow: ellipsis`).
//!
//! Only for text from left to right. The dots are painted, not taken from the font.

use app_units::Au;
use style::computed_values::text_wrap_mode::T as TextWrapMode;
use style::properties::ComputedValues;
use style::values::specified::text::TextOverflowSide;
use webrender_api::units::{LayoutPoint, LayoutRect, LayoutSize};
use webrender_api::{ColorF, CommonItemProperties, GlyphInstance};

use super::DisplayListBuilder;
use crate::fragment_tree::BoxFragmentWithStyle;
use crate::geom::{PhysicalPoint, PhysicalRect};
use crate::style_ext::ComputedValuesExt;

/// The distance between two dots and the size of one, as parts of the size of the font.
const STEP: f32 = 0.3;
const DOT: f32 = 0.12;

/// Where the text of a box must end.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextEdge {
    start: Au,
    end: Au,
    /// Whether the only line of the box goes past the end: every text of it leaves room for the
    /// dots. Otherwise only a text that goes past the end by itself is cut.
    is_line_cut: bool,
}

pub(super) fn edge(
    fragment: &BoxFragmentWithStyle<'_>,
    containing_block_origin: PhysicalPoint<Au>,
) -> Option<TextEdge> {
    let style: &ComputedValues = fragment.style();
    let end = &style.get_text().text_overflow.second;
    let is_hidden = !style
        .effective_overflow(fragment.base.flags)
        .x
        .eq(&style::computed_values::overflow_x::T::Visible);
    (*end == TextOverflowSide::Ellipsis && is_hidden && style.writing_mode.is_bidi_ltr())
        .then(|| {
            let content = fragment.content_rect();
            TextEdge {
                start: containing_block_origin.x + content.min_x(),
                end: containing_block_origin.x + content.max_x(),
                is_line_cut: *style.get_text_wrap_mode() == TextWrapMode::Nowrap &&
                    fragment.scrollable_overflow().max_x() > content.max_x() + Au::from_px(1),
            }
        })
}

/// Removes the glyphs that do not fit before the dots, and returns where the dots begin.
pub(super) fn cut(
    glyphs: &mut Vec<GlyphInstance>,
    text: PhysicalRect<Au>,
    edge: TextEdge,
    font_size: f32,
) -> Option<f32> {
    let dots = STEP * 3.0 * font_size;
    let limit = edge.end.to_f32_px() - dots;
    if limit < edge.start.to_f32_px() + dots ||
        (!edge.is_line_cut && text.max_x() <= edge.end + Au::from_px(1))
    {
        return None;
    }
    let end = text.max_x().to_f32_px();
    let fitting = (0..glyphs.len())
        .take_while(|index| glyphs.get(index + 1).map_or(end, |next| next.point.x) <= limit)
        .count();
    let start = glyphs.get(fitting)?.point.x;
    glyphs.truncate(fitting);
    // A text that begins after the limit follows another one, which has the dots.
    (start <= limit).then_some(start)
}

pub(super) fn paint_dots(
    builder: &mut DisplayListBuilder,
    common: &CommonItemProperties,
    start: f32,
    baseline: f32,
    font_size: f32,
    color: ColorF,
) {
    let size = (DOT * font_size).max(1.0);
    for index in 0..3 {
        let x = start + (index as f32 + 0.5) * STEP * font_size - size / 2.0;
        let bounds = LayoutRect::from_origin_and_size(
            LayoutPoint::new(x, baseline - size),
            LayoutSize::new(size, size),
        );
        builder.wr().push_rect(common, bounds, color);
    }
}

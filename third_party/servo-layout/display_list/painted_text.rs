/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! NOVA OS: backgrounds seen only through text (`background-clip: text`).
//!
//! WebRender cannot clip to glyphs. The text is painted in thin strips instead, each with
//! the color the background has there. Images are not supported.

use std::rc::Rc;

use style::color::AbsoluteColor;
use style::computed_values::background_clip::single_value::T as Clip;
use style::properties::ComputedValues;
use webrender_api::units::{LayoutPoint, LayoutRect, LayoutSize, LayoutVector2D};
use webrender_api::{self as wr, CommonItemProperties, ExtendMode, FontInstanceKey};

use super::background::{self, BackgroundPainter, get_cyclic};
use super::{BuilderForBoxFragment, DisplayListBuilder, TraversalState, gradient, rgba};
use crate::context::ResolvedImage;
use crate::replaced::NaturalSizes;

const STRIP: f32 = 2.0;
const MOST_STRIPS: f32 = 64.0;

enum Paint {
    Solid(wr::ColorF),
    Linear {
        bounds: LayoutRect,
        tile: LayoutSize,
        line: gradient::LinearGradient,
    },
}

/// The layers of a background, from the bottom to the top.
#[derive(Clone)]
pub(crate) struct TextBackground(Rc<Vec<Paint>>);

pub(super) fn has_text_background(style: &ComputedValues) -> bool {
    style.get_background().background_clip.0.contains(&Clip::Text)
}

pub(super) fn is_for_text(style: &ComputedValues, layer: usize) -> bool {
    *get_cyclic(&style.get_background().background_clip.0, layer) == Clip::Text
}

impl TextBackground {
    pub(super) fn new(
        fragment_builder: &BuilderForBoxFragment,
        builder: &mut DisplayListBuilder,
        state: &TraversalState,
        painter: &BackgroundPainter,
    ) -> Self {
        let style = painter.style;
        let background = style.get_background();
        let images = &background.background_image.0;
        let mut layers = Vec::new();
        let color = style.resolve_color(&background.background_color);
        if color.alpha > 0.0 && is_for_text(style, images.len() - 1) {
            layers.push(Paint::Solid(rgba(color)));
        }
        for (index, image) in images.iter().enumerate().rev() {
            if !is_for_text(style, index) {
                continue;
            }
            let layer = match builder.image_resolver.resolve_image(None, image) {
                Ok(ResolvedImage::Color(color)) => {
                    layers.push(Paint::Solid(rgba(style.resolve_color(color))));
                    continue;
                },
                Ok(ResolvedImage::Gradient(gradient)) => {
                    background::layout_layer(
                        fragment_builder,
                        painter,
                        builder,
                        state,
                        index,
                        NaturalSizes::empty(),
                    )
                    .map(|layer| (layer, gradient))
                },
                _ => None,
            };
            let Some((layer, gradient)) = layer else {
                continue;
            };
            layers.push(match gradient::linear_for_text(style, gradient, layer.tile_size) {
                Ok(line) => Paint::Linear {
                    bounds: layer.bounds,
                    tile: layer.tile_size + layer.tile_spacing,
                    line,
                },
                Err(color) => Paint::Solid(color),
            });
        }
        Self(Rc::new(layers))
    }

    pub(super) fn paint(
        &self,
        builder: &mut DisplayListBuilder,
        common: &CommonItemProperties,
        glyph_bounds: LayoutRect,
        text: LayoutRect,
        font: FontInstanceKey,
    ) {
        let mut push = |clip_rect: LayoutRect, color: wr::ColorF| {
            if color.a > 0.0 && !clip_rect.is_empty() {
                builder.webrender_display_list_builder.push_text(
                    &CommonItemProperties {
                        clip_rect,
                        ..*common
                    },
                    glyph_bounds,
                    &builder.glyph_buffer,
                    font,
                    color,
                    None,
                );
            }
        };
        for layer in self.0.iter() {
            match layer {
                Paint::Solid(color) => push(common.clip_rect, *color),
                Paint::Linear { bounds, tile, line } => {
                    let Some(area) = glyph_bounds.intersection(bounds) else {
                        continue;
                    };
                    let direction = line.end - line.start;
                    let middle = text.center();
                    let is_vertical = (direction.y * text.height()).abs() >
                        (direction.x * text.width()).abs();
                    let (start, end) = if is_vertical {
                        (area.min.y, area.max.y)
                    } else {
                        (area.min.x, area.max.x)
                    };
                    let step = ((end - start) / MOST_STRIPS).max(STRIP).ceil();
                    let mut from = start.floor();
                    while from < end {
                        let to = from + step;
                        let center = from + step / 2.0;
                        let (strip, point) = if is_vertical {
                            (
                                LayoutRect::new(
                                    LayoutPoint::new(area.min.x, from),
                                    LayoutPoint::new(area.max.x, to),
                                ),
                                LayoutPoint::new(middle.x, center),
                            )
                        } else {
                            (
                                LayoutRect::new(
                                    LayoutPoint::new(from, area.min.y),
                                    LayoutPoint::new(to, area.max.y),
                                ),
                                LayoutPoint::new(center, middle.y),
                            )
                        };
                        let place = point - bounds.min;
                        let place = LayoutVector2D::new(
                            place.x.rem_euclid(tile.width),
                            place.y.rem_euclid(tile.height),
                        );
                        push(strip, line.color_at(place.to_point()));
                        from = to;
                    }
                },
            }
        }
    }
}

impl gradient::LinearGradient {
    fn color_at(&self, point: LayoutPoint) -> wr::ColorF {
        let direction = self.end - self.start;
        let length = direction.square_length();
        let mut offset = if length > 0.0 {
            (point - self.start).dot(direction) / length
        } else {
            1.0
        };
        let (Some(first), Some(last)) = (self.stops.first(), self.stops.last()) else {
            return rgba(AbsoluteColor::TRANSPARENT_BLACK);
        };
        let span = last.offset - first.offset;
        if self.extend_mode == ExtendMode::Repeat && span > 0.0 {
            offset = first.offset + (offset - first.offset).rem_euclid(span);
        }
        if offset <= first.offset {
            return first.color;
        }
        for pair in self.stops.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if offset < b.offset {
                let t = (offset - a.offset) / (b.offset - a.offset);
                // Colors are mixed after multiplying them by their opacity.
                let alpha = a.color.a + (b.color.a - a.color.a) * t;
                if alpha <= 0.0 {
                    return rgba(AbsoluteColor::TRANSPARENT_BLACK);
                }
                let mix = |from: f32, to: f32| {
                    (from * a.color.a * (1.0 - t) + to * b.color.a * t) / alpha
                };
                return wr::ColorF::new(
                    mix(a.color.r, b.color.r),
                    mix(a.color.g, b.color.g),
                    mix(a.color.b, b.color.b),
                    alpha,
                );
            }
        }
        last.color
    }
}

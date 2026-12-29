/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! NOVA OS: icons drawn as a color seen through an image (`mask-image`).
//!
//! Only the color of the background is masked, and only by the opacity of one image. Other
//! contents are painted as if there was no mask.

use euclid::Size2D;
use style::values::computed::image::Image;
use webrender_api::units::LayoutRect;
use webrender_api::{self as wr, FilterOp, RasterSpace, StackingContextFlags, TransformStyle};

use super::background::{self, BackgroundPainter, Tiles, get_cyclic};
use super::conversions::ToWebRender;
use super::{BuilderForBoxFragment, DisplayListBuilder, TraversalState, rgba};
use crate::context::ResolvedImage;
use crate::replaced::NaturalSizes;

impl BuilderForBoxFragment<'_> {
    /// Returns whether the background was painted here.
    pub(super) fn build_masked_color(
        &self,
        builder: &mut DisplayListBuilder,
        state: &TraversalState,
        painter: &BackgroundPainter,
    ) -> bool {
        let style = painter.style;
        let svg = style.get_svg();
        let background = style.get_background();
        let [mask] = &svg.mask_image.0[..] else {
            return false;
        };
        let is_image = match mask {
            // An address with a fragment is most often a `<mask>`, which is not supported.
            Image::Url(url) => url.url().is_some_and(|url| {
                url.fragment().is_none() || url.scheme() == "data"
            }),
            Image::ImageSet(_) => true,
            _ => false,
        };
        if !is_image ||
            background.background_image.0.iter().any(|image| !matches!(image, Image::None))
        {
            return false;
        }
        let color = rgba(style.resolve_color(&background.background_color));
        if color.a <= 0.0 {
            return true;
        }

        let node = self.fragment.base.tag.map(|tag| tag.node);
        let (image, size) = match builder.image_resolver.resolve_image(node, mask) {
            Ok(ResolvedImage::Image { image, size, .. }) => (image, size),
            Ok(_) => return false,
            // Until the image arrives, nothing is seen through it.
            Err(_) => return true,
        };
        let painting_area = background::area_of_clip(self, *get_cyclic(&svg.mask_clip.0, 0));
        let Some(tiles) = background::place_tiles(
            painting_area,
            background::area_of_origin(self, *get_cyclic(&svg.mask_origin.0, 0)),
            NaturalSizes::of_image(&image, size.width, size.height),
            &Tiles {
                size: get_cyclic(&svg.mask_size.0, 0),
                repeat: get_cyclic(&svg.mask_repeat.0, 0),
                x: get_cyclic(&svg.mask_position_x.0, 0),
                y: get_cyclic(&svg.mask_position_y.0, 0),
            },
        ) else {
            return true;
        };
        let scale = builder.device_pixel_ratio.get();
        let Some(key) = builder.image_resolver.image_key_from_cached_image(
            &image,
            Size2D::new(tiles.tile_size.width * scale, tiles.tile_size.height * scale).to_i32(),
            node,
        ) else {
            return true;
        };

        let mut common = builder.common_properties(state, painting_area, style);
        if let Some(clip_chain_id) = self.border_edge_clip(builder, state, false) {
            common.clip_chain_id = clip_chain_id;
        }
        // Every pixel takes the color of the background, and keeps its own opacity.
        #[rustfmt::skip]
        let matrix = [
            0.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 0.0, color.a,
            color.r, color.g, color.b, 0.0,
        ];
        builder.wr().push_stacking_context(
            common.spatial_id,
            common.flags,
            None,
            TransformStyle::Flat,
            wr::MixBlendMode::Normal,
            &[FilterOp::ColorMatrix(matrix)],
            &[],
            RasterSpace::Screen,
            StackingContextFlags::empty(),
            None,
        );
        let bounds: LayoutRect = tiles.bounds;
        let rendering = style.get_image_rendering().to_webrender();
        if tiles.repeat {
            builder.wr().push_repeating_image(
                &common,
                bounds,
                tiles.tile_size,
                tiles.tile_spacing,
                rendering,
                wr::AlphaType::PremultipliedAlpha,
                key,
                wr::ColorF::WHITE,
            );
        } else {
            builder.wr().push_image(
                &common,
                bounds,
                rendering,
                wr::AlphaType::PremultipliedAlpha,
                key,
                wr::ColorF::WHITE,
            );
        }
        builder.wr().pop_stacking_context();
        builder.mark_is_paintable();
        true
    }
}

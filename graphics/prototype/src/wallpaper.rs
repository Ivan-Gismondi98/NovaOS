//! Sfondo del tema, ritagliato e ridotto alla dimensione dello schermo.

use std::path::Path;

use nova_theme::ThemeId;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

pub fn load(theme: ThemeId, width: u32, height: u32) -> Result<Pixmap, String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/design/wallpapers")
        .join(format!("{}.jpg", theme.0));
    let fail = |error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
    let data = std::fs::read(&path).map_err(|error| fail(&error))?;
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
    let pixels = decoder.decode().map_err(|error| fail(&error))?;
    let (source_width, source_height) = decoder
        .dimensions()
        .ok_or_else(|| fail(&"dimensioni assenti"))?;
    let size = tiny_skia::IntSize::from_wh(source_width as u32, source_height as u32)
        .ok_or_else(|| fail(&"dimensioni non valide"))?;
    let source = Pixmap::from_vec(pixels, size).ok_or_else(|| fail(&"dati incompleti"))?;

    let mut result = Pixmap::new(width, height).ok_or("dimensioni dello schermo non valide")?;
    // Copre tutto lo schermo: la parte in eccesso si divide fra i due lati.
    let scale = (width as f32 / size.width() as f32).max(height as f32 / size.height() as f32);
    let x = (width as f32 - size.width() as f32 * scale) / 2.0;
    let y = (height as f32 - size.height() as f32 * scale) / 2.0;
    result.draw_pixmap(
        0,
        0,
        source.as_ref(),
        &PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..PixmapPaint::default()
        },
        Transform::from_row(scale, 0.0, 0.0, scale, x, y),
        None,
    );
    Ok(result)
}

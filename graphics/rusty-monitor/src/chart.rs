//! Andamento recente, come immagine.

use nova_ui::core::Bitmap;
use nova_ui::theme::Color;

/// Misure mostrate: con una ogni due secondi sono due minuti.
pub(crate) const SAMPLES: usize = 60;
/// Pixel tra una colonna e l'altra.
const GAP: usize = 2;

/// Una colonna per misura, l'ultima a destra. Sotto a ognuna resta una traccia, così si vede anche dove non c'è nulla.
/// `values` vanno da zero a uno. Assente se lo spazio non basta.
pub(crate) fn draw(
    values: impl ExactSizeIterator<Item = f32>,
    (width, height): (u16, u16),
    color: Color,
    track: Color,
) -> Option<Bitmap> {
    let step = usize::from(width) / SAMPLES;
    let row = usize::from(width);
    let rows = usize::from(height);
    if step <= GAP || rows == 0 {
        return None;
    }
    let mut pixels = vec![0; row * rows * 4];
    let mut fill = |column: usize, top: usize, color: Color| {
        let pixel = premultiplied(color);
        for y in top..rows {
            let start = (y * row + column * step) * 4;
            let target = &mut pixels[start..start + (step - GAP) * 4];
            for part in target.as_chunks_mut::<4>().0 {
                *part = pixel;
            }
        }
    };
    for column in 0..SAMPLES {
        fill(column, rows - 2, track);
    }
    let first = SAMPLES.saturating_sub(values.len());
    let old = values.len().saturating_sub(SAMPLES);
    for (column, value) in (first..SAMPLES).zip(values.skip(old)) {
        let filled = (value.clamp(0.0, 1.0) * height as f32).round() as usize;
        if filled > 0 {
            fill(column, rows - filled, color);
        }
    }
    Bitmap::new(width, height, pixels)
}

fn premultiplied(color: Color) -> [u8; 4] {
    let part = |value: u8| (u16::from(value) * u16::from(color.a) / 255) as u8;
    [part(color.r), part(color.g), part(color.b), color.a]
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLOR: Color = Color::rgb(200, 100, 0);
    const TRACK: Color = Color::rgb(1, 2, 3);

    #[test]
    fn the_last_value_is_on_the_right() {
        let Some(bitmap) = draw([0.5].into_iter(), (240, 40), COLOR, TRACK) else {
            panic!("grafico assente");
        };
        let pixel = |x: usize, y: usize| &bitmap.pixels()[(y * 240 + x) * 4..][..4];
        assert_eq!(pixel(236, 20), [200, 100, 0, 255]);
        assert_eq!(pixel(236, 19), [0; 4]);
        assert_eq!(pixel(232, 39), [1, 2, 3, 255]);
        assert_eq!(pixel(239, 39), [0; 4]);
    }

    #[test]
    fn strange_values_and_sizes_are_harmless() {
        let values = [f32::NAN, -1.0, 7.0];
        assert!(draw(values.into_iter(), (240, 40), COLOR, TRACK).is_some());
        let many = std::iter::repeat_n(1.0, 100);
        assert!(draw(many, (240, 40), COLOR, TRACK).is_some());
        for size in [(0, 0), (240, 0), (100, 40)] {
            assert!(draw([1.0].into_iter(), size, COLOR, TRACK).is_none());
        }
    }
}

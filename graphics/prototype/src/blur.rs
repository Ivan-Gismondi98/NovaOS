//! Sfocatura approssimata: riduzione a un quarto, tre medie mobili e ingrandimento.

use tiny_skia::Pixmap;

const REDUCTION: usize = 4;
const CHANNELS: usize = 4;

struct Buffer {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

/// Copia sfocata della parte di `source` indicata, in pixel fisici.
pub fn backdrop(source: &Pixmap, x: u32, y: u32, width: u32, height: u32, sigma: f32) -> Vec<u8> {
    let small = reduce(
        source,
        x as usize,
        y as usize,
        width as usize,
        height as usize,
    );
    let small = blur(small, sigma / REDUCTION as f32);
    enlarge(&small, width as usize, height as usize)
}

/// Sfoca un'intera immagine, per le ombre.
pub fn image(source: &Pixmap, sigma: f32) -> Vec<u8> {
    backdrop(source, 0, 0, source.width(), source.height(), sigma)
}

fn reduce(source: &Pixmap, x: usize, y: usize, width: usize, height: usize) -> Buffer {
    let stride = source.width() as usize * CHANNELS;
    let data = source.data();
    let (small_width, small_height) = (width.div_ceil(REDUCTION), height.div_ceil(REDUCTION));
    let mut result = Vec::with_capacity(small_width * small_height * CHANNELS);
    for row in 0..small_height {
        let rows = (row * REDUCTION)..((row + 1) * REDUCTION).min(height);
        for column in 0..small_width {
            let columns = (column * REDUCTION)..((column + 1) * REDUCTION).min(width);
            let mut sum = [0_u32; CHANNELS];
            for line in rows.clone() {
                let start = (y + line) * stride + (x + columns.start) * CHANNELS;
                let end = start + columns.len() * CHANNELS;
                for pixel in data[start..end].as_chunks::<CHANNELS>().0 {
                    for (total, value) in sum.iter_mut().zip(pixel) {
                        *total += u32::from(*value);
                    }
                }
            }
            let count = (rows.len() * columns.len()) as u32;
            result.extend(sum.map(|total| ((total + count / 2) / count) as u8));
        }
    }
    Buffer {
        width: small_width,
        height: small_height,
        data: result,
    }
}

/// Tre medie mobili per asse approssimano bene una gaussiana.
fn blur(mut buffer: Buffer, sigma: f32) -> Buffer {
    for radius in box_radii(sigma) {
        // Ogni passaggio sfoca le righe e traspone: due passaggi coprono entrambi gli assi.
        buffer = blur_rows_transposed(&buffer, radius);
        buffer = blur_rows_transposed(&buffer, radius);
    }
    buffer
}

fn box_radii(sigma: f32) -> [usize; 3] {
    // La varianza di una media larga w è (w² - 1) / 12.
    let ideal = (12.0 * sigma * sigma / 3.0 + 1.0).sqrt();
    let radius = ((ideal - 1.0) / 2.0).floor();
    let width = 2.0 * radius + 1.0;
    let missing = (12.0 * sigma * sigma - 3.0 * (width * width - 1.0)) / (4.0 * width + 4.0);
    std::array::from_fn(|index| {
        let wider = (index as f32) + 0.5 < missing;
        radius as usize + usize::from(wider)
    })
}

fn blur_rows_transposed(source: &Buffer, radius: usize) -> Buffer {
    let (width, height) = (source.width, source.height);
    let mut data = vec![0; source.data.len()];
    let count = (2 * radius + 1) as u32;
    let pixel = |row: usize, column: usize| {
        let start = (row * width + column) * CHANNELS;
        &source.data[start..start + CHANNELS]
    };
    for row in 0..height {
        let mut sum = [0_u32; CHANNELS];
        for offset in 0..=2 * radius {
            let column = offset.saturating_sub(radius).min(width - 1);
            for (total, value) in sum.iter_mut().zip(pixel(row, column)) {
                *total += u32::from(*value);
            }
        }
        for column in 0..width {
            let start = (column * height + row) * CHANNELS;
            for (target, total) in data[start..start + CHANNELS].iter_mut().zip(sum) {
                *target = ((total + count / 2) / count) as u8;
            }
            let entering = pixel(row, (column + radius + 1).min(width - 1));
            let leaving = pixel(row, column.saturating_sub(radius));
            for ((total, add), remove) in sum.iter_mut().zip(entering).zip(leaving) {
                *total = *total + u32::from(*add) - u32::from(*remove);
            }
        }
    }
    Buffer {
        width: height,
        height: width,
        data,
    }
}

/// Ingrandimento bilineare in virgola fissa.
fn enlarge(small: &Buffer, width: usize, height: usize) -> Vec<u8> {
    const ONE: usize = 256;
    let position = |index: usize, limit: usize| {
        let scaled = ((2 * index + 1) * ONE / (2 * REDUCTION)).saturating_sub(ONE / 2);
        let first = (scaled / ONE).min(limit - 1);
        (first, (first + 1).min(limit - 1), (scaled % ONE) as u32)
    };
    let columns: Vec<_> = (0..width).map(|x| position(x, small.width)).collect();
    let mut result = Vec::with_capacity(width * height * CHANNELS);
    for y in 0..height {
        let (top, bottom, weight_y) = position(y, small.height);
        let row = |index: usize| {
            &small.data[index * small.width * CHANNELS..(index + 1) * small.width * CHANNELS]
        };
        let (top, bottom) = (row(top), row(bottom));
        for &(left, right, weight_x) in &columns {
            for channel in 0..CHANNELS {
                let mix = |line: &[u8]| {
                    u32::from(line[left * CHANNELS + channel]) * (256 - weight_x)
                        + u32::from(line[right * CHANNELS + channel]) * weight_x
                };
                let value = mix(top) * (256 - weight_y) + mix(bottom) * weight_y;
                result.push(((value + (1 << 15)) >> 16) as u8);
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_color_does_not_change() {
        let mut source = Pixmap::new(97, 41).unwrap();
        source.fill(tiny_skia::Color::from_rgba8(10, 120, 240, 255));
        let result = image(&source, 20.0);
        assert_eq!(result.len(), 97 * 41 * 4);
        assert!(
            result
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [10, 120, 240, 255])
        );
    }

    #[test]
    fn an_edge_becomes_a_symmetric_ramp() {
        let mut source = Pixmap::new(256, 16).unwrap();
        for (index, pixel) in source
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let value = if index % 256 < 128 { 0 } else { 255 };
            pixel.copy_from_slice(&[value, value, value, 255]);
        }
        let result = image(&source, 16.0);
        let red = |x: usize| i32::from(result[(8 * 256 + x) * 4]);
        assert!((red(127) + red(128) - 255).abs() <= 6);
        // Una gaussiana vale circa il 16% a una deviazione standard dal bordo.
        assert!((red(112) - 41).abs() <= 8, "{}", red(112));
        assert!((0..255).all(|x| red(x) <= red(x + 1) + 1));
    }

    #[test]
    fn box_widths_match_the_requested_variance() {
        for sigma in [3.0_f32, 6.0, 7.5, 12.0] {
            let variance: f32 = box_radii(sigma)
                .iter()
                .map(|radius| ((2 * radius + 1).pow(2) - 1) as f32 / 12.0)
                .sum();
            assert!((variance.sqrt() - sigma).abs() < 0.6, "{sigma}");
        }
    }
}

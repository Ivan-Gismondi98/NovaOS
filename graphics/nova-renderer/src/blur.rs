//! Sfocatura approssimata: riduzione, tre medie mobili e ingrandimento.

use alloc::vec;
use alloc::vec::Vec;

use crate::Area;

/// Le zone sfocate iniziano su multipli di questo valore, il lato più grande dei quadrati di
/// cui si calcola la media.
pub const GRID: usize = 8;
const CHANNELS: usize = 4;

/// Una sfocatura ampia, tipica degli schermi 4K, non ha dettagli da perdere con quadrati più
/// grandi e costa molto meno.
fn step(sigma: f32) -> usize {
    if sigma >= 48.0 { GRID } else { GRID / 2 }
}

struct Buffer {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

/// Immagine sfocata senza ingrandimento: ogni pixel ne vale un quadrato dell'originale.
#[derive(Clone, Debug)]
pub struct Small {
    /// Lato del quadrato.
    pub step: usize,
    /// Pixel di una riga.
    pub width: usize,
    /// Quattro byte per pixel, come nell'originale.
    pub data: Vec<u8>,
}

/// Sfoca un'intera immagine, larga `width`, senza ingrandirla. Dopo una sfocatura ampia i quadrati quasi non si
/// distinguono, e occupa molta meno memoria.
pub fn small(source: &[u8], width: u32, height: u32, sigma: f32) -> Small {
    let step = step(sigma);
    let area = Area {
        x: 0,
        y: 0,
        width,
        height,
    };
    let small = reduce(source, width as usize * CHANNELS, step, area);
    let Buffer { width, data, .. } = blur(small, sigma / step as f32);
    Small { step, width, data }
}

/// Copia sfocata della parte `area` di un'immagine larga `source_width`, in pixel.
pub fn backdrop(source: &[u8], source_width: u32, area: Area, sigma: f32) -> Vec<u8> {
    let step = step(sigma);
    let small = reduce(source, source_width as usize * CHANNELS, step, area);
    let small = blur(small, sigma / step as f32);
    enlarge(&small, step, area.width as usize, area.height as usize)
}

/// Sfoca un'intera immagine, per le ombre.
pub fn image(source: &[u8], width: u32, height: u32, sigma: f32) -> Vec<u8> {
    let whole = Area {
        x: 0,
        y: 0,
        width,
        height,
    };
    backdrop(source, width, whole, sigma)
}

/// Media di quadrati di pixel. Prima si sommano le righe intere: il compilatore può così usare
/// le istruzioni vettoriali.
fn reduce(data: &[u8], stride: usize, step: usize, area: Area) -> Buffer {
    let [x, y, width, height] = [area.x, area.y, area.width, area.height].map(|side| side as usize);
    let (small_width, small_height) = (width.div_ceil(step), height.div_ceil(step));
    let mut result = Vec::with_capacity(small_width * small_height * CHANNELS);
    let mut sums = vec![0_u16; width * CHANNELS];
    for row in 0..small_height {
        let lines = (row * step)..((row + 1) * step).min(height);
        let count = lines.len();
        sums.fill(0);
        for line in lines {
            let start = (y + line) * stride + x * CHANNELS;
            let pixels = &data[start..start + width * CHANNELS];
            for (total, value) in sums.iter_mut().zip(pixels) {
                *total += u16::from(*value);
            }
        }
        for group in sums.chunks(step * CHANNELS) {
            let mut total = [0_u32; CHANNELS];
            for pixel in group.as_chunks::<CHANNELS>().0 {
                for (total, value) in total.iter_mut().zip(pixel) {
                    *total += u32::from(*value);
                }
            }
            let count = (count * group.len() / CHANNELS) as u32;
            result.extend(total.map(|total| ((total + count / 2) / count) as u8));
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
    let ideal = libm::sqrtf(12.0 * sigma * sigma / 3.0 + 1.0);
    let radius = libm::floorf((ideal - 1.0) / 2.0);
    let width = 2.0 * radius + 1.0;
    let missing = (12.0 * sigma * sigma - 3.0 * (width * width - 1.0)) / (4.0 * width + 4.0);
    core::array::from_fn(|index| {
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

/// Ingrandimento bilineare in virgola fissa: prima in orizzontale, poi fra coppie di righe.
fn enlarge(small: &Buffer, step: usize, width: usize, height: usize) -> Vec<u8> {
    const ONE: usize = 128;
    let position = |index: usize, limit: usize| {
        let scaled = ((2 * index + 1) * ONE / (2 * step)).saturating_sub(ONE / 2);
        let first = (scaled / ONE).min(limit - 1);
        (first, (first + 1).min(limit - 1), (scaled % ONE) as u16)
    };
    let columns: Vec<_> = (0..width).map(|x| position(x, small.width)).collect();
    // Valori fino a 255 × 128: entrano in 16 bit.
    let mut wide = Vec::with_capacity(width * small.height * CHANNELS);
    for line in small.data.chunks_exact(small.width * CHANNELS) {
        let pixels = line.as_chunks::<CHANNELS>().0;
        for &(left, right, weight) in &columns {
            let (left, right) = (pixels[left], pixels[right]);
            wide.extend::<[u16; CHANNELS]>(core::array::from_fn(|channel| {
                u16::from(left[channel]) * (128 - weight) + u16::from(right[channel]) * weight
            }));
        }
    }
    let row_length = width * CHANNELS;
    let mut result = vec![0; row_length * height];
    for (y, target) in result.chunks_exact_mut(row_length).enumerate() {
        let (top, bottom, weight) = position(y, small.height);
        let row = |index: usize| &wide[index * row_length..(index + 1) * row_length];
        let weight = u32::from(weight);
        for ((target, top), bottom) in target.iter_mut().zip(row(top)).zip(row(bottom)) {
            let value = u32::from(*top) * (128 - weight) + u32::from(*bottom) * weight;
            *target = ((value + (1 << 13)) >> 14) as u8;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_color_does_not_change() {
        let source = [10, 120, 240, 255].repeat(97 * 41);
        let result = image(&source, 97, 41, 20.0);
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
        let mut source = vec![0; 256 * 16 * 4];
        for (index, pixel) in source.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let value = if index % 256 < 128 { 0 } else { 255 };
            pixel.copy_from_slice(&[value, value, value, 255]);
        }
        let result = image(&source, 256, 16, 16.0);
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

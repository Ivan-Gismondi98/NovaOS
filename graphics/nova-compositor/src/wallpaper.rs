use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use crate::blend::PIXEL;

/// Lato massimo di uno sfondo, in pixel.
const MAX_SIDE: usize = 8192;
/// Parti in cui si divide un pixel nell'ingrandimento.
const ONE: usize = 256;

/// Immagine di sfondo opaca.
#[derive(Clone, Debug)]
pub struct Wallpaper {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
}

impl Wallpaper {
    /// Legge un'immagine JPEG.
    pub fn decode(data: &[u8]) -> Result<Self, String> {
        let options = DecoderOptions::default()
            .set_max_width(MAX_SIDE)
            .set_max_height(MAX_SIDE)
            .jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
        let pixels = decoder
            .decode()
            .map_err(|error| format!("sfondo illeggibile: {error}"))?;
        let (width, height) = decoder.dimensions().unwrap_or_default();
        if width == 0 || height == 0 || pixels.len() != width * height * PIXEL {
            return Err("sfondo incompleto".into());
        }
        Ok(Self {
            pixels,
            width,
            height,
        })
    }

    /// Immagine che copre uno schermo per intero: la parte in eccesso si divide fra due lati.
    pub(crate) fn covering(&self, width: usize, height: usize) -> Vec<u8> {
        // Ridurre molto in una volta sola salterebbe dei pixel.
        if self.width >= 2 * width && self.height >= 2 * height {
            return self.halved().covering(width, height);
        }
        // Parte dell'immagine che ha le proporzioni dello schermo.
        let (used_width, used_height) = if self.width * height > self.height * width {
            ((self.height * width / height).max(1), self.height)
        } else {
            (self.width, (self.width * height / width).max(1))
        };
        let left = (self.width - used_width) / 2;
        let top = (self.height - used_height) / 2;
        // Pixel di origine attorno al centro di quello di arrivo, e peso del secondo.
        let position = |index: usize, count: usize, start: usize, used: usize, limit: usize| {
            let center = (2 * index + 1) * used * ONE / (2 * count);
            let place = start * ONE + center.saturating_sub(ONE / 2);
            let first = (place / ONE).min(limit - 1);
            (first, (first + 1).min(limit - 1), place % ONE)
        };
        let columns: Vec<_> = (0..width)
            .map(|x| position(x, width, left, used_width, self.width))
            .collect();
        let mut result = Vec::with_capacity(width * height * PIXEL);
        for y in 0..height {
            let (upper, lower, down) = position(y, height, top, used_height, self.height);
            let (upper, lower) = (self.row(upper), self.row(lower));
            for &(before, after, across) in &columns {
                result.extend::<[u8; PIXEL]>(core::array::from_fn(|channel| {
                    let mix = |row: &[[u8; PIXEL]]| {
                        usize::from(row[before][channel]) * (ONE - across)
                            + usize::from(row[after][channel]) * across
                    };
                    let value = mix(upper) * (ONE - down) + mix(lower) * down;
                    ((value + ONE * ONE / 2) / (ONE * ONE)) as u8
                }));
            }
        }
        result
    }

    fn row(&self, y: usize) -> &[[u8; PIXEL]] {
        let stride = self.width * PIXEL;
        self.pixels[y * stride..(y + 1) * stride].as_chunks().0
    }

    fn halved(&self) -> Self {
        let (width, height) = (self.width / 2, self.height / 2);
        let mut pixels = Vec::with_capacity(width * height * PIXEL);
        for y in 0..height {
            let rows = [self.row(2 * y), self.row(2 * y + 1)];
            for x in 0..width {
                pixels.extend::<[u8; PIXEL]>(core::array::from_fn(|channel| {
                    let near = rows.map(|row| {
                        u16::from(row[2 * x][channel]) + u16::from(row[2 * x + 1][channel])
                    });
                    ((near[0] + near[1] + 2) / 4) as u8
                }));
            }
        }
        Self {
            pixels,
            width,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    fn gradient(width: usize, height: usize) -> Wallpaper {
        let pixel = |index: usize| [(index % width * 255 / (width - 1)) as u8, 7, 9, 255];
        Wallpaper {
            pixels: (0..width * height).flat_map(pixel).collect(),
            width,
            height,
        }
    }

    #[test]
    fn it_covers_any_screen() {
        let source = gradient(64, 36);
        for (width, height) in [(64, 36), (32, 18), (10, 90), (200, 20), (1, 1), (129, 77)] {
            let result = source.covering(width, height);
            assert_eq!(result.len(), width * height * PIXEL);
            let pixels = result.as_chunks::<PIXEL>().0;
            assert!(pixels.iter().all(|pixel| pixel[1..] == [7, 9, 255]));
            assert!(pixels[..width].is_sorted_by_key(|pixel| pixel[0]));
        }
        assert_eq!(source.covering(64, 36), source.pixels);
    }

    #[test]
    fn the_excess_is_split_between_two_sides() {
        let result = gradient(101, 11).covering(11, 11);
        let center = result.as_chunks::<PIXEL>().0[5][0];
        assert!((126..=129).contains(&center), "{center}");
    }

    #[test]
    fn wrong_data_is_refused() {
        assert!(Wallpaper::decode(&[]).is_err());
        assert!(Wallpaper::decode(&vec![0xff; 5000]).is_err());
    }
}

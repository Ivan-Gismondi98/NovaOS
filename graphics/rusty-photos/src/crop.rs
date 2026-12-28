//! Parte visibile di un'immagine, alla dimensione in cui si mostra.

use nova_ui::core::Bitmap;

/// Pixel preparati, al massimo: poco più di uno schermo Full HD. Oltre, l'immagine viene adattata disegnandola.
const MAX_PIXELS: f32 = 2_500_000.0;

/// Zona di un'immagine, in pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Zone {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// Prepara `zone`, da mostrare ingrandita `zoom` volte. Ridotta è la media dei pixel, ingrandita sfuma da uno all'altro.
pub(crate) fn crop(picture: &Bitmap, zone: Zone, zoom: f32) -> Option<Bitmap> {
    // Il doppio di quanto serve, se c'è: resta nitida anche dove un punto vale più pixel.
    let factor = if zoom < 1.0 {
        (zoom * 2.0).min(1.0)
    } else {
        zoom
    };
    let pixels = zone.width * zone.height * factor * factor;
    let factor = factor * (MAX_PIXELS / pixels).min(1.0).sqrt();
    let measure = |length: f32| (length * factor).round().clamp(1.0, f32::from(u16::MAX)) as usize;
    let to = (measure(zone.width), measure(zone.height));
    let data = if factor <= 1.0 {
        average(picture, zone, to)
    } else {
        blend(picture, zone, to)
    };
    Bitmap::new(to.0 as u16, to.1 as u16, data)
}

/// Pixel di origine per ognuno di quelli di arrivo: dal primo compreso all'ultimo escluso.
fn spans(start: f32, length: f32, count: usize, side: usize) -> Vec<(usize, usize)> {
    let step = length / count as f32;
    (0..count)
        .map(|index| {
            let at = |index: usize| (start + index as f32 * step).round().max(0.0) as usize;
            let first = at(index).min(side - 1);
            (first, at(index + 1).clamp(first + 1, side))
        })
        .collect()
}

fn average(picture: &Bitmap, zone: Zone, to: (usize, usize)) -> Vec<u8> {
    let (width, height) = (usize::from(picture.width()), usize::from(picture.height()));
    let columns = spans(zone.x, zone.width, to.0, width);
    let rows = spans(zone.y, zone.height, to.1, height);
    let mut data = Vec::with_capacity(to.0 * to.1 * 4);
    let mut sums = vec![[0_u32; 4]; to.0];
    for (top, bottom) in rows {
        sums.fill([0; 4]);
        for row in picture.pixels()[top * width * 4..bottom * width * 4].chunks_exact(width * 4) {
            let pixels = row.as_chunks::<4>().0;
            for (sum, &(left, right)) in sums.iter_mut().zip(&columns) {
                for pixel in &pixels[left..right] {
                    for (sum, value) in sum.iter_mut().zip(pixel) {
                        *sum += u32::from(*value);
                    }
                }
            }
        }
        for (sum, &(left, right)) in sums.iter().zip(&columns) {
            let count = ((right - left) * (bottom - top)) as u32;
            data.extend(sum.map(|sum| (sum / count) as u8));
        }
    }
    data
}

fn blend(picture: &Bitmap, zone: Zone, to: (usize, usize)) -> Vec<u8> {
    let (width, height) = (usize::from(picture.width()), usize::from(picture.height()));
    // I due pixel più vicini, e quanto conta il secondo su 256.
    let near = |start: f32, length: f32, count: usize, side: usize| -> Vec<(usize, usize, u32)> {
        let step = length / count as f32;
        (0..count)
            .map(|index| {
                let at = (start + (index as f32 + 0.5) * step - 0.5).clamp(0.0, (side - 1) as f32);
                let first = at as usize;
                let part = ((at - first as f32) * 256.0) as u32;
                (first, (first + 1).min(side - 1), part)
            })
            .collect()
    };
    let columns = near(zone.x, zone.width, to.0, width);
    let rows = near(zone.y, zone.height, to.1, height);
    let pixels = picture.pixels().as_chunks::<4>().0;
    let mut data = Vec::with_capacity(to.0 * to.1 * 4);
    for (top, bottom, down) in rows {
        let (above, below) = (
            &pixels[top * width..][..width],
            &pixels[bottom * width..][..width],
        );
        for &(left, right, across) in &columns {
            for channel in 0..4 {
                let mix = |row: &[[u8; 4]]| {
                    u32::from(row[left][channel]) * (256 - across)
                        + u32::from(row[right][channel]) * across
                };
                data.push(((mix(above) * (256 - down) + mix(below) * down) >> 16) as u8);
            }
        }
    }
    data
}

/// Gira l'immagine di un quarto in senso orario.
pub(crate) fn turn(picture: &Bitmap) -> Option<Bitmap> {
    let (width, height) = (usize::from(picture.width()), usize::from(picture.height()));
    let pixels = picture.pixels().as_chunks::<4>().0;
    let mut data = Vec::with_capacity(pixels.len() * 4);
    for x in 0..width {
        for y in (0..height).rev() {
            data.extend(pixels[y * width + x]);
        }
    }
    Bitmap::new(picture.height(), picture.width(), data)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]
mod tests {
    use super::*;

    fn gray(width: u16, values: &[u8]) -> Bitmap {
        let data: Vec<u8> = values
            .iter()
            .flat_map(|&value| [value, value, value, 255])
            .collect();
        Bitmap::new(width, (values.len() / usize::from(width)) as u16, data).unwrap()
    }

    fn values(picture: &Bitmap) -> Vec<u8> {
        picture
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| pixel[0])
            .collect()
    }

    #[test]
    fn a_zone_is_shown_at_the_requested_size() {
        let picture = gray(4, &[0, 100, 200, 40, 20, 120, 220, 60]);
        let zone = |x, width| Zone {
            x,
            y: 0.0,
            width,
            height: 2.0,
        };
        assert_eq!(
            values(&crop(&picture, zone(1.0, 2.0), 1.0).unwrap()),
            [100, 200, 120, 220]
        );
        // A un quarto si prepara la metà, che sullo schermo si riduce ancora.
        assert_eq!(
            values(&crop(&picture, zone(0.0, 4.0), 0.25).unwrap()),
            [60, 130]
        );
        let larger = crop(&picture, zone(0.0, 4.0), 4.0).unwrap();
        assert_eq!((larger.width(), larger.height()), (16, 8));
        let row = &values(&larger)[..16];
        assert_eq!((row[0], row[5], row[9]), (0, 87, 187));
    }

    #[test]
    fn a_large_zone_stays_within_the_limit() {
        let picture = Bitmap::new(3000, 2000, vec![7; 3000 * 2000 * 4]).unwrap();
        let zone = Zone {
            x: 0.0,
            y: 0.0,
            width: 3000.0,
            height: 2000.0,
        };
        for zoom in [0.7, 1.0, 8.0] {
            let shown = crop(&picture, zone, zoom).unwrap();
            let pixels = f32::from(shown.width()) * f32::from(shown.height());
            assert!(pixels < MAX_PIXELS * 1.01 && pixels > MAX_PIXELS * 0.9);
            assert!(shown.pixels().iter().all(|value| *value == 7));
        }
    }

    #[test]
    fn four_turns_give_the_same_picture() {
        let picture = gray(3, &[1, 2, 3, 4, 5, 6]);
        let once = turn(&picture).unwrap();
        assert_eq!((once.width(), values(&once)), (2, vec![4, 1, 5, 2, 6, 3]));
        let again = turn(&turn(&turn(&once).unwrap()).unwrap()).unwrap();
        assert_eq!(values(&again), values(&picture));
    }
}

//! Immagini e zone.

use alloc::vec;
use alloc::vec::Vec;

/// Zona, in punti o in pixel. Può essere vuota.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub(crate) fn new([x, y, width, height]: [i32; 4]) -> Self {
        Self {
            x,
            y,
            width: width.max(0),
            height: height.max(0),
        }
    }

    pub(crate) fn sized(width: i32, height: i32) -> Self {
        Self::new([0, 0, width, height])
    }

    #[must_use]
    pub fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub(crate) fn right(self) -> i32 {
        self.x.saturating_add(self.width)
    }

    pub(crate) fn bottom(self) -> i32 {
        self.y.saturating_add(self.height)
    }

    pub(crate) fn contains(self, x: i32, y: i32) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }

    #[must_use]
    pub(crate) fn moved(self, x: i32, y: i32) -> Self {
        Self {
            x: self.x.saturating_add(x),
            y: self.y.saturating_add(y),
            ..self
        }
    }

    #[must_use]
    pub(crate) fn within(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        Self::new([x, y, right.saturating_sub(x), bottom.saturating_sub(y)])
    }

    /// La più piccola zona che contiene entrambe.
    #[must_use]
    pub fn joined(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Self::new([x, y, right.saturating_sub(x), bottom.saturating_sub(y)])
    }

    /// Da punti a pixel, arrotondando verso l'esterno.
    #[must_use]
    pub(crate) fn scaled(self, percent: i32) -> Self {
        let limit = |value: i64| value.clamp(i32::MIN.into(), i32::MAX.into()) as i32;
        let product = |value: i32| i64::from(value) * i64::from(percent);
        let start = |value: i32| limit(product(value).div_euclid(100));
        let end = |value: i32| limit((product(value) + 99).div_euclid(100));
        let (x, y) = (start(self.x), start(self.y));
        let width = end(self.right()).saturating_sub(x);
        Self::new([x, y, width, end(self.bottom()).saturating_sub(y)])
    }
}

/// Byte di un pixel.
pub(crate) const PIXEL: usize = 4;

/// Immagine già copiata dalla memoria del programma: rosso, verde, blu e opacità, con i colori già moltiplicati.
#[derive(Default)]
pub(crate) struct Picture {
    pub(crate) width: i32,
    pub(crate) height: i32,
    pixels: Vec<u8>,
}

impl Picture {
    /// `None` se manca la memoria.
    pub(crate) fn new(width: i32, height: i32) -> Option<Self> {
        let length = usize::try_from(width).ok()?;
        let length = length.checked_mul(usize::try_from(height).ok()?)?;
        let length = length.checked_mul(PIXEL)?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(length).ok()?;
        pixels.resize(length, 0);
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    fn row(&self, y: i32) -> Option<&[u8]> {
        let stride = self.width as usize * PIXEL;
        let start = usize::try_from(y).ok()? * stride;
        self.pixels.get(start..start + stride)
    }

    /// Una parte di una riga, in cui copiare i pixel del programma.
    pub(crate) fn row_mut(&mut self, x: i32, y: i32, width: i32) -> Option<&mut [u8]> {
        let stride = self.width as usize * PIXEL;
        let start = usize::try_from(y).ok()? * stride + usize::try_from(x).ok()? * PIXEL;
        self.pixels
            .get_mut(start..start + usize::try_from(width).ok()? * PIXEL)
    }

    /// Mette sopra `target`, una riga di pixel opachi che comincia in `left`, ciò che di questa immagine cade alla riga
    /// `y`. L'immagine occupa `place`, nelle stesse unità, e si adatta se le dimensioni sono diverse.
    pub(crate) fn draw(&self, place: Rect, y: i32, left: i32, target: &mut [u8]) {
        if place.is_empty() || !(place.y..place.bottom()).contains(&y) {
            return;
        }
        let source_y = scale(y.saturating_sub(place.y), self.height, place.height);
        let Some(row) = self.row(source_y) else {
            return;
        };
        let columns = Rect::new([left, 0, (target.len() / PIXEL) as i32, 1]).within(Rect {
            y: 0,
            height: 1,
            ..place
        });
        let first = (columns.x - left) as usize * PIXEL;
        let Some(target) = target.get_mut(first..first + columns.width as usize * PIXEL) else {
            return;
        };
        let target = target.as_chunks_mut().0;
        let row = row.as_chunks().0;
        if place.width == self.width {
            // Il caso di quasi tutte le immagini.
            let start = columns.x.saturating_sub(place.x) as usize;
            let row = row.get(start..).unwrap_or_default();
            for (target, source) in target.iter_mut().zip(row) {
                cover(target, *source);
            }
            return;
        }
        for (x, target) in (columns.x..).zip(target) {
            let source = scale(x.saturating_sub(place.x), self.width, place.width);
            if let Some(source) = row.get(source as usize) {
                cover(target, *source);
            }
        }
    }
}

/// Mette un pixel sopra uno opaco.
fn cover(target: &mut [u8; PIXEL], source: [u8; PIXEL]) {
    match source[3] {
        255 => *target = source,
        0 => {}
        alpha => {
            let rest = 255 - u16::from(alpha);
            for (target, source) in target.iter_mut().zip(source) {
                let behind = (u16::from(*target) * rest + 127) / 255;
                *target = source.saturating_add(behind as u8);
            }
        }
    }
}

fn scale(value: i32, source: i32, target: i32) -> i32 {
    if source == target {
        value
    } else {
        (i64::from(value) * i64::from(source) / i64::from(target.max(1))) as i32
    }
}

/// Formati che ogni programma può usare: blu, verde, rosso e opacità, oppure un byte senza significato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Transparent,
    Opaque,
}

impl Format {
    pub(crate) const ALL: [Self; 2] = [Self::Transparent, Self::Opaque];

    pub(crate) fn convert(self, pixels: &mut [u8]) {
        for pixel in pixels.as_chunks_mut::<PIXEL>().0 {
            pixel.swap(0, 2);
            if self == Self::Opaque {
                pixel[3] = 255;
            }
        }
    }
}

/// Riga opaca su cui si disegna.
pub(crate) fn background(width: usize) -> Vec<u8> {
    let mut row = vec![0; width * PIXEL];
    for pixel in row.as_chunks_mut::<PIXEL>().0 {
        pixel[3] = 255;
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_join_and_scale_outwards() {
        let first = Rect::new([1, 1, 2, 2]);
        assert_eq!(first.joined(Rect::default()), first);
        assert_eq!(
            first.joined(Rect::new([5, 0, 1, 1])),
            Rect::new([1, 0, 5, 3])
        );
        assert_eq!(first.scaled(150), Rect::new([1, 1, 4, 4]));
        assert!(first.within(Rect::new([9, 9, 1, 1])).is_empty());
        let huge = Rect::new([i32::MAX, i32::MIN, i32::MAX, i32::MAX]);
        assert!(huge.moved(i32::MAX, i32::MIN).within(first).is_empty());
    }

    #[test]
    fn pictures_blend_and_stretch() {
        let mut picture = Picture::new(2, 1).unwrap();
        let row = picture.row_mut(0, 0, 2).unwrap();
        row.copy_from_slice(&[0, 0, 200, 9, 0, 0, 100, 128]);
        Format::Opaque.convert(&mut row[..4]);
        Format::Transparent.convert(&mut row[4..]);
        let mut target = background(5);
        target[16..19].fill(100);
        picture.draw(Rect::new([1, 0, 4, 1]), 0, 0, &mut target);
        assert_eq!(target[4..8], [200, 0, 0, 255]);
        assert_eq!(target[8..12], [200, 0, 0, 255]);
        assert_eq!(target[16..20], [150, 50, 50, 255]);
        assert_eq!(target[..4], [0, 0, 0, 255]);
        // Fuori dall'immagine non cambia nulla.
        let old = target.clone();
        picture.draw(Rect::new([1, 0, 4, 1]), 1, 0, &mut target);
        picture.draw(Rect::new([-9, 0, 4, 1]), 0, 0, &mut target);
        assert_eq!(target, old);
        assert!(Picture::new(-1, 4).is_none());
        assert!(Picture::new(i32::MAX, i32::MAX).is_none());
    }
}

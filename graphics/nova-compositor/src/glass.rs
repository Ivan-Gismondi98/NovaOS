//! Ciò che si vede attraverso le superfici trasparenti: lo sfondo sfocato, mai le altre finestre.
//!
//! I temi garantiscono la leggibilità del testo rispetto allo sfondo; il contenuto delle altre finestre può invece
//! avere qualsiasi colore. Lo sfondo cambia di rado, quindi si sfoca una volta sola.

use alloc::vec;

use nova_renderer::blur::{Small, small};

use crate::Zone;
use crate::blend::{PIXEL, make_opaque, put_behind};

#[derive(Debug)]
pub(crate) struct Glass(Small);

impl Glass {
    /// `sigma` è l'ampiezza della sfocatura, in pixel.
    pub(crate) fn new(background: &[u8], width: u32, height: u32, sigma: f32) -> Self {
        Self(small(background, width, height, sigma))
    }

    /// Vetro di un colore solo, per misurare quanto costa.
    pub(crate) fn plain(width: usize, height: usize) -> Self {
        const STEP: usize = 4;
        let (width, height) = (width.div_ceil(STEP), height.div_ceil(STEP));
        Self(Small {
            step: STEP,
            width,
            data: vec![255; width * height * PIXEL],
        })
    }

    /// Divide una riga dello schermo nei tratti che hanno dietro un solo colore.
    fn tiles<'a>(
        &self,
        row: &'a mut [u8],
        y: i32,
        x: i32,
    ) -> impl Iterator<Item = ([u8; 3], i32, &'a mut [u8])> {
        let Small { step, width, data } = &self.0;
        let step = *step;
        let start = y as usize / step * width * PIXEL;
        let line = data[start..start + width * PIXEL].as_chunks::<PIXEL>().0;
        let (mut rest, mut x) = (row, x as usize);
        core::iter::from_fn(move || {
            if rest.is_empty() {
                return None;
            }
            let length = ((step - x % step) * PIXEL).min(rest.len());
            let (tile, next) = core::mem::take(&mut rest).split_at_mut(length);
            rest = next;
            let [r, g, b, _] = line[x / step];
            let place = x as i32;
            x += length / PIXEL;
            Some(([r, g, b], place, tile))
        })
    }

    /// Rende opaca una riga che inizia nel punto `(x, y)` dello schermo.
    pub(crate) fn fill(&self, row: &mut [u8], y: i32, x: i32) {
        for (color, _, tile) in self.tiles(row, y, x) {
            make_opaque(tile, color);
        }
    }

    /// Come [`Self::fill`], ma solo all'interno di `shape`.
    pub(crate) fn fill_shape(&self, row: &mut [u8], y: i32, x: i32, shape: &Shape) {
        for (color, x, tile) in self.tiles(row, y, x) {
            put_behind(tile, color, (x..).map(|x| shape.coverage(x, y)));
        }
    }
}

/// Rettangolo con gli angoli arrotondati, in pixel dello schermo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shape {
    pub(crate) zone: Zone,
    pub(crate) radius: i32,
}

impl Shape {
    /// Opacità della forma in un pixel.
    pub(crate) fn coverage(&self, x: i32, y: i32) -> u8 {
        let Zone {
            left,
            top,
            right,
            bottom,
        } = self.zone;
        if x < left || x >= right || y < top || y >= bottom {
            return 0;
        }
        // Distanza dai due lati più vicini, se è minore del raggio.
        let side =
            |start: i32, end: i32, value: i32| self.radius - (value - start).min(end - 1 - value);
        let (across, down) = (side(left, right, x), side(top, bottom, y));
        if across <= 0 || down <= 0 {
            return 255;
        }
        let (across, down) = (across as f32 - 0.5, down as f32 - 0.5);
        let distance = libm::sqrtf(across * across + down * down);
        ((self.radius as f32 - distance + 0.5).clamp(0.0, 1.0) * 255.0) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_wallpaper_shows_through_only_inside_the_shape() {
        let background = [200, 100, 50, 255].repeat(100 * 40);
        let glass = Glass::new(&background, 100, 40, 8.0);
        let mut row = vec![0; 90 * PIXEL];
        glass.fill(&mut row, 39, 3);
        assert!(
            row.as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [200, 100, 50, 255])
        );

        let shape = Shape {
            zone: Zone::new(10, 5, 60, 35),
            radius: 10,
        };
        let mut row = vec![0; 100 * PIXEL];
        glass.fill_shape(&mut row, 20, 0, &shape);
        for (x, pixel) in (0..).zip(row.as_chunks::<4>().0) {
            let is_inside = (10..60).contains(&x);
            assert_eq!(pixel[3], if is_inside { 255 } else { 0 }, "{x}");
        }
        // L'angolo resta fuori, e gli angoli sono simmetrici.
        assert_eq!(shape.coverage(10, 5), 0);
        assert_eq!(shape.coverage(13, 8), shape.coverage(56, 31));
        assert_eq!(shape.coverage(20, 5), 255);
    }
}

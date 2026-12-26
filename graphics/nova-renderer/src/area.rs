use alloc::vec::Vec;

use nova_ui_core::Rect;

use crate::blur;

/// Memoria su cui si disegna.
pub struct Target<'a> {
    /// Rosso, verde, blu e opacità, premoltiplicati. La scena si aggiunge a ciò che contiene.
    pub data: &'a mut [u8],
    pub width: u32,
    pub height: u32,
    /// Pixel fisici per ogni pixel logico.
    pub scale: f32,
    /// Posizione sullo schermo, in pixel fisici. Diversa da zero quando si ridisegna solo una parte;
    /// se la scena contiene sfocature deve essere multipla di [`blur::GRID`].
    pub origin: (u32, u32),
}

impl Target<'_> {
    pub fn area(&self) -> Area {
        Area {
            x: self.origin.0,
            y: self.origin.1,
            width: self.width,
            height: self.height,
        }
    }

    /// Copia sfocata di una zona dello schermo, che deve essere tutta nella memoria.
    pub fn blurred(&self, area: Area, sigma: f32) -> Vec<u8> {
        let area = Area {
            x: area.x - self.origin.0,
            y: area.y - self.origin.1,
            ..area
        };
        blur::backdrop(self.data, self.width, area, sigma)
    }
}

/// Zona dello schermo in pixel fisici.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    pub fn right(self) -> u32 {
        self.x + self.width
    }

    pub fn bottom(self) -> u32 {
        self.y + self.height
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        Self::between(
            self.x.max(other.x),
            self.y.max(other.y),
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        )
    }

    pub fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }

    fn between(left: u32, top: u32, right: u32, bottom: u32) -> Option<Self> {
        (right > left && bottom > top).then(|| Self {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        })
    }

    /// Pixel toccati da un rettangolo logico, allineati alla griglia della sfocatura: così il
    /// risultato non cambia quando si ridisegna solo una parte.
    pub fn covering(rect: Rect, scale: f32, limit: Self) -> Option<Self> {
        let grid = blur::GRID as u32;
        let start = |value: f32| (value * scale).max(0.0) as u32 / grid * grid;
        let end =
            |value: f32| (libm::ceilf((value * scale).max(0.0)) as u32).next_multiple_of(grid);
        Self::between(
            start(rect.x),
            start(rect.y),
            end(rect.right()),
            end(rect.bottom()),
        )?
        .intersection(limit)
    }
}

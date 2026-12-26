//! Interfaccia comune ai candidati, così ricevono la stessa scena.

use std::time::Duration;

use nova_ui_core::{Rect, Scene, TextMeasurer};
use tiny_skia::Pixmap;

use crate::blur;
use crate::icons::IconStore;

/// Asse larghezza approvato per l'interfaccia, in percentuale.
pub const UI_WIDTH: f32 = nova_theme::base::FONT_UI_WIDTH;

pub struct Target<'a> {
    /// Contiene lo sfondo e riceve la scena: colori premoltiplicati, opaco.
    pub frame: &'a mut Pixmap,
    /// Pixel fisici per ogni pixel logico.
    pub scale: f32,
    /// Posizione di `frame` sullo schermo, in pixel fisici. Diversa da zero quando si ridisegna
    /// solo una parte; deve essere multipla di [`blur::GRID`].
    pub origin: (u32, u32),
}

/// Tempo speso per la sfocatura dentro a un disegno.
#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    pub blur: Duration,
}

pub trait Engine: TextMeasurer {
    fn name(&self) -> &'static str;

    fn render(
        &mut self,
        scene: &Scene,
        target: Target<'_>,
        icons: &mut IconStore,
    ) -> Result<Timing, String>;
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
        let end = |value: f32| ((value * scale).max(0.0).ceil() as u32).next_multiple_of(grid);
        Self::between(
            start(rect.x),
            start(rect.y),
            end(rect.right()),
            end(rect.bottom()),
        )?
        .intersection(limit)
    }
}

impl Target<'_> {
    pub fn area(&self) -> Area {
        Area {
            x: self.origin.0,
            y: self.origin.1,
            width: self.frame.width(),
            height: self.frame.height(),
        }
    }

    /// Sfondo sfocato di una zona dello schermo.
    pub fn blurred(&self, area: Area, sigma: f32) -> Vec<u8> {
        let (x, y) = (area.x - self.origin.0, area.y - self.origin.1);
        blur::backdrop(self.frame, x, y, area.width, area.height, sigma)
    }
}

/// Dimensione fisica di un'icona e posizione allineata ai pixel.
pub fn icon_place(rect: Rect, scale: f32) -> (f32, f32, u32) {
    let size = (rect.width * scale).round().max(1.0);
    (
        (rect.x * scale).round(),
        (rect.y * scale).round(),
        size as u32,
    )
}

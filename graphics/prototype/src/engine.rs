//! Interfaccia comune ai candidati, così ricevono la stessa scena.

use std::time::Duration;

use nova_ui_core::{Rect, Scene, TextMeasurer};
use tiny_skia::Pixmap;

use crate::icons::IconStore;

/// Asse larghezza approvato per l'interfaccia, in percentuale.
pub const UI_WIDTH: f32 = nova_theme::base::FONT_UI_WIDTH;

pub struct Target<'a> {
    /// Contiene lo sfondo e riceve la scena: colori premoltiplicati, opaco.
    pub frame: &'a mut Pixmap,
    /// Pixel fisici per ogni pixel logico.
    pub scale: f32,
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

/// Rettangolo fisico intero contenuto nel frame, come (x, y, larghezza, altezza).
pub fn pixel_area(rect: Rect, scale: f32, frame: &Pixmap) -> Option<(u32, u32, u32, u32)> {
    let clamp = |value: f32, limit: u32| value.clamp(0.0, limit as f32) as u32;
    let left = clamp((rect.x * scale).floor(), frame.width());
    let top = clamp((rect.y * scale).floor(), frame.height());
    let right = clamp((rect.right() * scale).ceil(), frame.width());
    let bottom = clamp((rect.bottom() * scale).ceil(), frame.height());
    (right > left && bottom > top).then(|| (left, top, right - left, bottom - top))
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

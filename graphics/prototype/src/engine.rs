//! Interfaccia comune ai candidati, così ricevono la stessa scena.

use nova_renderer::{Background, Renderer, Retained, VelloEngine};
use tiny_skia::Pixmap;

pub use nova_renderer::{Area, Target, Timing, icon_place};

pub trait Engine: Renderer {
    fn name(&self) -> &'static str;
}

impl Engine for VelloEngine {
    fn name(&self) -> &'static str {
        "vello_cpu + parley"
    }
}

/// Tutta l'immagine, che contiene lo sfondo e riceve la scena.
pub fn target(frame: &mut Pixmap, scale: f32) -> Target<'_> {
    let (width, height) = (frame.width(), frame.height());
    Target {
        data: frame.data_mut(),
        width,
        height,
        scale,
        origin: (0, 0),
    }
}

pub fn retained(background: &Pixmap, scale: f32) -> Retained {
    let image = Background::Image(background.data().to_vec());
    Retained::new(image, background.width(), background.height(), scale)
}

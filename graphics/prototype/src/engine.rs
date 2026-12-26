//! Interfaccia comune ai candidati, così ricevono la stessa scena.

use nova_renderer::VelloEngine;
use nova_ui_core::{Scene, TextMeasurer};
use tiny_skia::Pixmap;

use crate::icons::IconStore;

pub use nova_renderer::{Area, Timing, icon_place};

pub struct Target<'a> {
    /// Contiene lo sfondo e riceve la scena: colori premoltiplicati, opaco.
    pub frame: &'a mut Pixmap,
    /// Pixel fisici per ogni pixel logico.
    pub scale: f32,
    /// Posizione di `frame` sullo schermo, in pixel fisici. Diversa da zero quando si ridisegna
    /// solo una parte; deve essere multipla di [`nova_renderer::blur::GRID`].
    pub origin: (u32, u32),
}

impl Target<'_> {
    pub fn memory(&mut self) -> nova_renderer::Target<'_> {
        let (width, height) = (self.frame.width(), self.frame.height());
        nova_renderer::Target {
            data: self.frame.data_mut(),
            width,
            height,
            scale: self.scale,
            origin: self.origin,
        }
    }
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

impl Engine for VelloEngine {
    fn name(&self) -> &'static str {
        "vello_cpu + parley"
    }

    fn render(
        &mut self,
        scene: &Scene,
        mut target: Target<'_>,
        icons: &mut IconStore,
    ) -> Result<Timing, String> {
        self.draw(scene, target.memory(), icons)
    }
}

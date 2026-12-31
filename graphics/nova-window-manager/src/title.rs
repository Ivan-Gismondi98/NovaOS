//! Titoli disegnati dalla scrivania, che ha anche i caratteri installati dall'utente.

use alloc::sync::Arc;
use alloc::vec::Vec;

use nova_display_protocol::{Scale, TitleImage};

use crate::{ClientId, Violation, WindowManager};

/// Titolo già disegnato, da colorare. Un byte di opacità per pixel, una riga dopo l'altra.
#[derive(Debug, PartialEq, Eq)]
pub struct DrawnTitle {
    pub scale: Scale,
    pub width: u16,
    pub height: u16,
    pub coverage: Vec<u8>,
}

impl WindowManager {
    /// Accetta un titolo disegnato dalla scrivania. Chiama `read`, che restituisce l'immagine, solo se serve: la finestra
    /// può essere stata chiusa, o avere già un altro titolo.
    pub fn draw_title(
        &mut self,
        client: ClientId,
        image: &TitleImage,
        read: impl FnOnce() -> Vec<u8>,
    ) -> Result<(), Violation> {
        if !self.is_desktop(client) {
            return Err(Violation);
        }
        let mut windows = self.windows.iter_mut();
        let window = windows.find(|window| {
            window.number == image.number && !window.is_panel() && window.title == image.title
        });
        let Some(window) = window else {
            return Ok(());
        };
        let coverage = read();
        if coverage.len() != image.length() {
            return Err(Violation);
        }
        window.drawn_title = Some(Arc::new(DrawnTitle {
            scale: image.scale,
            width: image.width,
            height: image.height,
            coverage,
        }));
        Ok(())
    }
}

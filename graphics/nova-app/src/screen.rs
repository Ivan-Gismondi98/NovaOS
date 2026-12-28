//! Immagini dello schermo, con il permesso `schermo`.
//!
//! L'immagine è quella dell'intero schermo, comprese le finestre delle altre applicazioni e la propria. Il puntatore non
//! c'è. Mentre un'applicazione legge lo schermo il sistema lo dice all'utente.

use crate::Error;

/// Byte di ogni pixel: rosso, verde, blu e opacità, che è sempre piena.
pub const CHANNELS: usize = 4;

/// Ciò che mostrava uno schermo.
#[derive(Clone, PartialEq, Eq)]
pub struct Screenshot {
    /// In pixel.
    pub width: u32,
    pub height: u32,
    /// Una riga dopo l'altra, con [`CHANNELS`] byte per pixel. Uno schermo 4K occupa 33 MB.
    pub pixels: Vec<u8>,
}

/// Il contenuto non deve finire nei registri.
impl std::fmt::Debug for Screenshot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Screenshot({}x{})", self.width, self.height)
    }
}

impl Screenshot {
    /// Immagine ridotta, per esempio per [`Node::image`](crate::ui::core::Node::image), con il lato più lungo di `side`
    /// pixel al massimo. Prende un pixel ogni tanti: il testo piccolo non si legge.
    ///
    /// Assente se le dimensioni non corrispondono ai pixel.
    #[must_use]
    pub fn preview(&self, side: u16) -> Option<crate::ui::core::Bitmap> {
        let (width, height) = (self.width as usize, self.height as usize);
        if width == 0 || height == 0 || self.pixels.len() != width * height * CHANNELS {
            return None;
        }
        let longest = width.max(height);
        let side = usize::from(side).min(longest);
        let reduce = |length: usize| (length * side / longest).max(1);
        let (columns, rows) = (reduce(width), reduce(height));
        let mut pixels = Vec::with_capacity(columns * rows * CHANNELS);
        for row in 0..rows {
            for column in 0..columns {
                // Dal centro di ogni riquadro.
                let y = (2 * row + 1) * height / (2 * rows);
                let x = (2 * column + 1) * width / (2 * columns);
                let start = (y * width + x) * CHANNELS;
                pixels.extend_from_slice(&self.pixels[start..start + CHANNELS]);
            }
        }
        crate::ui::core::Bitmap::new(
            u16::try_from(columns).ok()?,
            u16::try_from(rows).ok()?,
            pixels,
        )
    }
}

/// Legge tutti gli schermi in uso.
///
/// Senza il permesso risponde [`Error::Denied`]. Se lo schermo è bloccato, o cambia proprio in quel momento, risponde
/// [`Error::Unavailable`]: si può riprovare. Attende al massimo 5 secondi, di solito pochi centesimi.
pub fn capture() -> Result<Vec<Screenshot>, Error> {
    #[cfg(target_os = "nova")]
    return crate::system::capture();
    #[cfg(not(target_os = "nova"))]
    Err(Error::NotNova)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ogni pixel contiene la propria posizione.
    fn screenshot(width: u32, height: u32) -> Screenshot {
        let rows = 0..height;
        let pixels =
            rows.flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, 0, u8::MAX]));
        Screenshot {
            width,
            height,
            pixels: pixels.collect(),
        }
    }

    #[test]
    fn the_preview_keeps_the_proportions() {
        let preview = screenshot(200, 100).preview(20).unwrap();
        assert_eq!((preview.width(), preview.height()), (20, 10));
        assert_eq!(preview.pixels()[..8], [5, 5, 0, 255, 15, 5, 0, 255]);
        assert_eq!(preview.pixels()[796..], [195, 95, 0, 255]);
        let line = screenshot(200, 1).preview(20).unwrap();
        assert_eq!((line.width(), line.height()), (20, 1));
    }

    #[test]
    fn a_small_screen_is_not_enlarged() {
        let preview = screenshot(8, 4).preview(1_000).unwrap();
        assert_eq!((preview.width(), preview.height()), (8, 4));
        assert_eq!(preview.pixels(), screenshot(8, 4).pixels);
    }

    #[test]
    fn wrong_sizes_have_no_preview() {
        let mut wrong = screenshot(8, 4);
        wrong.pixels.pop();
        assert!(wrong.preview(4).is_none());
        assert!(screenshot(0, 4).preview(4).is_none());
        assert_eq!(format!("{wrong:?}"), "Screenshot(8x4)");
    }
}

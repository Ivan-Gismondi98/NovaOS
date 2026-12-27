use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;

/// Immagine fornita dall'applicazione. Le copie condividono gli stessi pixel.
#[derive(Clone)]
pub struct Bitmap {
    width: u16,
    height: u16,
    pixels: Arc<Vec<u8>>,
}

impl Bitmap {
    /// `pixels` contiene righe di rosso, verde, blu e opacità, premoltiplicati. Assente se le dimensioni sono nulle o
    /// non corrispondono.
    #[must_use]
    pub fn new(width: u16, height: u16, pixels: Vec<u8>) -> Option<Self> {
        let length = usize::from(width) * usize::from(height) * 4;
        (length > 0 && pixels.len() == length).then(|| Self {
            width,
            height,
            pixels: Arc::new(pixels),
        })
    }

    #[must_use]
    pub fn width(&self) -> u16 {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> u16 {
        self.height
    }

    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

/// Uguali se sono la stessa immagine: confrontare i pixel a ogni frame costerebbe troppo.
impl PartialEq for Bitmap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.pixels, &other.pixels)
    }
}

impl fmt::Debug for Bitmap {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Bitmap({}x{})", self.width, self.height)
    }
}

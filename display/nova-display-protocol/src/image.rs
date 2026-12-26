use crate::Size;

/// Byte di un pixel: rosso, verde, blu e opacità, su 8 bit, con i colori già moltiplicati per
/// l'opacità.
pub const PIXEL_LENGTH: usize = 4;
const PAGE: usize = 4096;

/// Una delle due immagini di una finestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Image {
    First,
    Second,
}

impl Image {
    pub const ALL: [Self; 2] = [Self::First, Self::Second];

    #[must_use]
    pub fn other(self) -> Self {
        match self {
            Self::First => Self::Second,
            Self::Second => Self::First,
        }
    }

    pub(crate) fn decode(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|image| *image as u8 == code)
    }
}

/// Posizione delle due immagini nella memoria condivisa. Le righe sono contigue, dall'alto; ogni
/// immagine comincia da una nuova pagina.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    size: Size,
}

impl Layout {
    /// Dimensioni in pixel, vedere [`Size::scaled`].
    #[must_use]
    pub const fn new(size: Size) -> Self {
        Self { size }
    }

    #[must_use]
    pub const fn size(self) -> Size {
        self.size
    }

    /// Byte di una riga.
    #[must_use]
    pub const fn stride(self) -> usize {
        self.size.width() as usize * PIXEL_LENGTH
    }

    /// Byte di un'immagine.
    #[must_use]
    pub const fn image_length(self) -> usize {
        self.stride() * self.size.height() as usize
    }

    #[must_use]
    pub fn offset(self, image: Image) -> usize {
        match image {
            Image::First => 0,
            Image::Second => self.image_length().next_multiple_of(PAGE),
        }
    }

    /// Byte della memoria condivisa. Quella consegnata può essere più grande.
    #[must_use]
    pub const fn length(self) -> usize {
        2 * self.image_length().next_multiple_of(PAGE)
    }
}

/// L'immagine è già in mano al servizio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotDrawable;

/// Immagini di una memoria che il programma può modificare: le altre le sta usando il servizio.
///
/// Anche il servizio ne tiene una per finestra, per rifiutare chi presenta due volte la stessa
/// immagine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Images {
    drawable: [bool; 2],
}

impl Default for Images {
    /// Memoria appena consegnata.
    fn default() -> Self {
        Self {
            drawable: [true; 2],
        }
    }
}

impl Images {
    /// Un'immagine da disegnare, se c'è.
    #[must_use]
    pub fn drawable(&self) -> Option<Image> {
        Image::ALL
            .into_iter()
            .find(|image| self.drawable[*image as usize])
    }

    /// Da chiamare per ogni [`crate::Request::Present`].
    pub fn present(&mut self, image: Image) -> Result<(), NotDrawable> {
        if !self.drawable[image as usize] {
            return Err(NotDrawable);
        }
        self.drawable[image as usize] = false;
        Ok(())
    }

    /// Da chiamare per ogni [`crate::EventKind::Released`].
    pub fn release(&mut self, image: Image) {
        self.drawable[image as usize] = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MAX_SIDE;

    #[test]
    fn images_fit_without_overlapping() {
        for (width, height) in [(1, 1), (1024, 1), (1025, 1), (3840, 2160), (8192, 8192)] {
            let layout = Layout::new(Size::new(width, height).unwrap());
            assert!(layout.offset(Image::Second) >= layout.image_length());
            assert_eq!(layout.offset(Image::Second) % PAGE, 0);
            assert!(layout.offset(Image::Second) + layout.image_length() <= layout.length());
            assert_eq!(layout.length() % PAGE, 0);
        }
        let largest = Layout::new(Size::new(MAX_SIDE, MAX_SIDE).unwrap());
        assert_eq!(largest.length(), 512 << 20);
    }

    #[test]
    fn an_image_in_use_cannot_be_presented() {
        let mut images = Images::default();
        assert_eq!(images.drawable(), Some(Image::First));
        assert_eq!(images.present(Image::First), Ok(()));
        assert_eq!(images.drawable(), Some(Image::Second));
        assert_eq!(images.present(Image::First), Err(NotDrawable));
        assert_eq!(images.present(Image::Second), Ok(()));
        assert_eq!(images.drawable(), None);
        images.release(Image::First);
        assert_eq!(images.drawable(), Some(Image::First));
    }
}

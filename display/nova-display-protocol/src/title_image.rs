use crate::{Scale, Title};

/// Byte di un titolo disegnato, al massimo: bastano per una riga larga quanto uno schermo.
pub const MAX_TITLE_IMAGE: usize = 128 * 1024;

/// Titolo di una finestra disegnato dalla scrivania, vedere [`crate::Request::DrawTitle`].
///
/// L'immagine ha solo l'opacità di ogni pixel, un byte ciascuno, una riga dopo l'altra: il colore lo sceglie il servizio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleImage {
    /// Vedere [`crate::OpenWindow::number`].
    pub number: u64,
    /// Ciò che mostra. Se intanto il titolo è cambiato l'immagine non serve più.
    pub title: Title,
    /// Per quale ingrandimento è disegnata.
    pub scale: Scale,
    /// In pixel, mai zero.
    pub width: u16,
    pub height: u16,
}

impl TitleImage {
    const HEADER: usize = 14;
    /// Byte del messaggio, al massimo.
    pub(crate) const MAX_LENGTH: usize = Self::HEADER + Title::MAX_LENGTH;

    /// Byte dell'immagine.
    #[must_use]
    pub fn length(&self) -> usize {
        usize::from(self.width) * usize::from(self.height)
    }

    pub(crate) fn encode(&self, put: &mut impl FnMut(&[u8])) {
        put(&self.number.to_le_bytes());
        put(&self.scale.percent().to_le_bytes());
        put(&self.width.to_le_bytes());
        put(&self.height.to_le_bytes());
        put(self.title.as_bytes());
    }

    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        let (number, rest) = data.split_first_chunk()?;
        let (&[a, b, c, d, e, f], title) = rest.split_first_chunk()?;
        let image = Self {
            number: u64::from_le_bytes(*number),
            title: Title::decode(title)?,
            scale: Scale::new(u16::from_le_bytes([a, b]))?,
            width: u16::from_le_bytes([c, d]),
            height: u16::from_le_bytes([e, f]),
        };
        (1..=MAX_TITLE_IMAGE)
            .contains(&image.length())
            .then_some(image)
    }
}

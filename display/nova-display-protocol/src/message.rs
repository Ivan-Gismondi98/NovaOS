use crate::Title;

/// Testo di una notifica. Vale per entrambe le parti ciò che vale per [`Title`]: sono righe sole, senza caratteri che le
/// mostrino diverse da come sono.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message {
    pub title: Title,
    /// Può mancare.
    pub text: Title,
}

impl Message {
    /// Byte, al massimo.
    pub const MAX_LENGTH: usize = 2 + 2 * Title::MAX_LENGTH;

    /// Toglie i caratteri non ammessi e ciò che supera la lunghezza massima.
    #[must_use]
    pub fn new(title: &str, text: &str) -> Self {
        Self {
            title: Title::new(title),
            text: Title::new(text),
        }
    }

    pub(crate) fn encode(&self, put: &mut impl FnMut(&[u8])) {
        let title = self.title.as_bytes();
        put(&(title.len() as u16).to_le_bytes());
        put(title);
        put(self.text.as_bytes());
    }

    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        let (title, text) = split(data)?;
        Some(Self {
            title: Title::decode(title)?,
            text: Title::decode(text)?,
        })
    }
}

/// Separa la prima parte, preceduta dalla sua lunghezza, dal resto.
pub(crate) fn split(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, rest) = data.split_first_chunk()?;
    rest.split_at_checked(u16::from_le_bytes(*length).into())
}

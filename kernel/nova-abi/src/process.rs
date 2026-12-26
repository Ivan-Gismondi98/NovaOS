/// Versione di [`StartHeader`].
pub const START_VERSION: u32 = 1;
/// Pagine di stack di un processo, se chi lo avvia non ne chiede altre.
pub const DEFAULT_STACK_PAGES: u32 = 16;
/// Numero massimo di pagine di stack.
pub const MAX_STACK_PAGES: u32 = 2048;

/// Descrive un processo da avviare nella chiamata `Start`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct StartHeader {
    pub version: u32,
    /// Pagine di stack, comprese in [`Self::pages`]. Zero indica [`DEFAULT_STACK_PAGES`]; il massimo è
    /// [`MAX_STACK_PAGES`].
    pub stack_pages: u32,
    /// Pagine a disposizione del processo e di quelli che avvierà, sottratte a chi lo avvia finché
    /// non terminano tutti.
    pub pages: u64,
    /// Primi due argomenti del processo.
    pub arguments: [u64; 2],
    /// Handle da consegnare come terzo argomento, o zero.
    pub handle: u64,
}

impl StartHeader {
    pub const SIZE: usize = 40;

    /// Contenuto della struttura in memoria.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let words = [
            u64::from(self.version) | u64::from(self.stack_pages) << 32,
            self.pages,
            self.arguments[0],
            self.arguments[1],
            self.handle,
        ];
        let mut bytes = [0; Self::SIZE];
        for (target, word) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(words) {
            *target = word.to_le_bytes();
        }
        bytes
    }

    #[must_use]
    pub fn from_bytes(bytes: &[u8; Self::SIZE]) -> Self {
        let mut words = [0; Self::SIZE / 8];
        for (word, source) in words.iter_mut().zip(bytes.as_chunks::<8>().0) {
            *word = u64::from_le_bytes(*source);
        }
        Self {
            version: words[0] as u32,
            stack_pages: (words[0] >> 32) as u32,
            pages: words[1],
            arguments: [words[2], words[3]],
            handle: words[4],
        }
    }
}

/// Come è finito un processo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Uscita volontaria, con un codice.
    Exited(u32),
    /// Errore del processore, con il suo numero.
    Failed(u8),
    /// Fermato da chi ne aveva il diritto.
    Stopped,
}

impl Outcome {
    /// Valore restituito dalla chiamata `GetOutcome`.
    #[must_use]
    pub fn encode(self) -> u64 {
        match self {
            Self::Exited(code) => 1 << 32 | u64::from(code),
            Self::Failed(vector) => 2 << 32 | u64::from(vector),
            Self::Stopped => 3 << 32,
        }
    }

    #[must_use]
    pub fn decode(value: u64) -> Option<Self> {
        match value >> 32 {
            1 => Some(Self::Exited(value as u32)),
            2 => Some(Self::Failed(value as u8)),
            3 => Some(Self::Stopped),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use core::mem::offset_of;

    use super::*;

    #[test]
    fn bytes_match_the_structure() {
        let header = StartHeader {
            version: 1,
            stack_pages: 2,
            pages: 3,
            arguments: [4, 5],
            handle: 6,
        };
        let bytes = header.to_bytes();
        assert_eq!(StartHeader::from_bytes(&bytes), header);
        assert_eq!(size_of::<StartHeader>(), StartHeader::SIZE);
        assert_eq!(bytes[offset_of!(StartHeader, stack_pages)], 2);
        assert_eq!(bytes[offset_of!(StartHeader, pages)], 3);
        assert_eq!(bytes[offset_of!(StartHeader, arguments)], 4);
        assert_eq!(bytes[offset_of!(StartHeader, handle)], 6);
    }

    #[test]
    fn outcomes_survive_the_round_trip() {
        for outcome in [
            Outcome::Exited(0),
            Outcome::Exited(u32::MAX),
            Outcome::Failed(14),
            Outcome::Stopped,
        ] {
            assert_eq!(Outcome::decode(outcome.encode()), Some(outcome));
        }
        assert_eq!(Outcome::decode(0), None);
    }
}

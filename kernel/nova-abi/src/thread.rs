/// Versione di [`ThreadHeader`].
pub const THREAD_VERSION: u32 = 1;

/// Descrive un thread da avviare nella chiamata `CreateThread`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ThreadHeader {
    pub version: u32,
    /// Pagine di stack, come [`crate::StartHeader::stack_pages`]. Possono superare quelle del processo, che
    /// conta solo quelle usate. Le fornisce il kernel, che le riprende alla fine del thread.
    pub stack_pages: u32,
    /// Funzione da eseguire, che non deve ritornare.
    pub entry: u64,
    /// Suoi primi due argomenti.
    pub arguments: [u64; 2],
}

impl ThreadHeader {
    pub const SIZE: usize = 32;

    #[must_use]
    pub fn from_bytes(bytes: &[u8; Self::SIZE]) -> Self {
        let mut words = [0; Self::SIZE / 8];
        for (word, source) in words.iter_mut().zip(bytes.as_chunks::<8>().0) {
            *word = u64::from_le_bytes(*source);
        }
        Self {
            version: words[0] as u32,
            stack_pages: (words[0] >> 32) as u32,
            entry: words[1],
            arguments: [words[2], words[3]],
        }
    }
}

#[cfg(test)]
mod tests {
    use core::mem::offset_of;

    use super::*;

    #[test]
    fn bytes_match_the_structure() {
        let mut bytes = [0; ThreadHeader::SIZE];
        bytes[offset_of!(ThreadHeader, version)] = 1;
        bytes[offset_of!(ThreadHeader, stack_pages)] = 2;
        bytes[offset_of!(ThreadHeader, entry)] = 3;
        bytes[offset_of!(ThreadHeader, arguments)] = 4;
        bytes[offset_of!(ThreadHeader, arguments) + 8] = 5;
        let header = ThreadHeader {
            version: 1,
            stack_pages: 2,
            entry: 3,
            arguments: [4, 5],
        };
        assert_eq!(size_of::<ThreadHeader>(), ThreadHeader::SIZE);
        assert_eq!(ThreadHeader::from_bytes(&bytes), header);
    }
}

/// Versione di [`MessageHeader`].
pub const MESSAGE_VERSION: u32 = 1;
/// Byte di dati in un messaggio.
pub const MAX_DATA: usize = 1024;
/// Handle in un messaggio.
pub const MAX_HANDLES: usize = 4;

/// Descrive un messaggio nelle chiamate `Send` e `Receive`.
///
/// In ricezione `length` e `handle_count` indicano prima lo spazio disponibile, poi quanto è
/// arrivato; se lo spazio non basta, quanto ne serve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MessageHeader {
    pub version: u32,
    pub handle_count: u32,
    /// Indirizzo dei dati.
    pub data: u64,
    pub length: u64,
    pub handles: [u64; MAX_HANDLES],
    /// Protocollo del servizio e sua versione, scelti da chi invia. Il kernel non li interpreta.
    pub protocol: u32,
    /// Tipo di messaggio, definito dal protocollo.
    pub kind: u32,
    /// Processo che ha inviato il messaggio, scritto dal kernel: chi invia non può falsificarlo.
    pub sender: u64,
}

impl MessageHeader {
    pub const SIZE: usize = 72;

    /// Contenuto della struttura in memoria.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let [first, second, third, fourth] = self.handles;
        let words = [
            u64::from(self.version) | u64::from(self.handle_count) << 32,
            self.data,
            self.length,
            first,
            second,
            third,
            fourth,
            u64::from(self.protocol) | u64::from(self.kind) << 32,
            self.sender,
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
            handle_count: (words[0] >> 32) as u32,
            data: words[1],
            length: words[2],
            handles: [words[3], words[4], words[5], words[6]],
            protocol: words[7] as u32,
            kind: (words[7] >> 32) as u32,
            sender: words[8],
        }
    }
}

#[cfg(test)]
mod tests {
    use core::mem::offset_of;

    use super::*;

    #[test]
    fn bytes_match_the_structure() {
        let header = MessageHeader {
            version: 1,
            handle_count: 2,
            data: 3,
            length: 4,
            handles: [5, 6, 7, 8],
            protocol: 9,
            kind: 10,
            sender: 11,
        };
        let bytes = header.to_bytes();
        assert_eq!(MessageHeader::from_bytes(&bytes), header);

        assert_eq!(size_of::<MessageHeader>(), MessageHeader::SIZE);
        let at = |offset: usize| u32::from(bytes[offset]);
        assert_eq!(at(offset_of!(MessageHeader, version)), 1);
        assert_eq!(at(offset_of!(MessageHeader, handle_count)), 2);
        assert_eq!(at(offset_of!(MessageHeader, data)), 3);
        assert_eq!(at(offset_of!(MessageHeader, length)), 4);
        assert_eq!(at(offset_of!(MessageHeader, handles)), 5);
        assert_eq!(at(offset_of!(MessageHeader, protocol)), 9);
        assert_eq!(at(offset_of!(MessageHeader, kind)), 10);
        assert_eq!(at(offset_of!(MessageHeader, sender)), 11);
    }
}

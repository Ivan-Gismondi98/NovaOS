//! Pacchetti di una coda, vedere [`Call::CreateQueue`](crate::Call::CreateQueue).

/// Byte che una coda conserva finché nessuno li prende.
pub const QUEUE_CAPACITY: usize = 256 * 1024;
/// Lunghezza massima di un pacchetto. Con [`Call::Wait`](crate::Call::Wait) chi invia è pronto solo se ne entrerebbe uno
/// così.
pub const MAX_RECORD: usize = QUEUE_CAPACITY / 2;
/// Pacchetti che una coda conserva.
pub const MAX_RECORDS: usize = 512;
/// Handle in un pacchetto.
pub const MAX_RECORD_HANDLES: usize = 128;
/// Byte della nota che accompagna un pacchetto.
pub const MAX_NOTE: usize = 16 * 1024;

pub const RECORD_VERSION: u32 = 1;

/// Argomento di [`Call::SendRecord`](crate::Call::SendRecord) e [`Call::TakeRecord`](crate::Call::TakeRecord). Chi
/// riceve indica lo spazio disponibile e ritrova al suo posto ciò che è arrivato.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecordHeader {
    pub version: u32,
    pub flags: u32,
    /// Indirizzo dei byte e loro numero.
    pub data: u64,
    pub length: u64,
    /// Lo stesso per la nota, che arriva insieme ai primi byte.
    pub note: u64,
    pub note_length: u64,
    /// Indirizzo degli handle, da 8 byte ciascuno, e loro numero.
    pub handles: u64,
    pub handle_count: u64,
}

impl RecordHeader {
    pub const SIZE: usize = 56;

    /// Se il pacchetto non entra nello spazio indicato, il resto si legge con la prossima chiamata. Altrimenti va
    /// perduto.
    pub const KEEP_REST: u32 = 1;
    /// Legge i byte senza prendere il pacchetto: nota e handle restano dove sono, ma ne scrive il numero.
    pub const PEEK: u32 = 2;

    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut bytes = [0; Self::SIZE];
        bytes[..4].copy_from_slice(&self.version.to_le_bytes());
        bytes[4..8].copy_from_slice(&self.flags.to_le_bytes());
        let numbers = [
            self.data,
            self.length,
            self.note,
            self.note_length,
            self.handles,
            self.handle_count,
        ];
        bytes[8..].copy_from_slice(numbers.map(u64::to_le_bytes).as_flattened());
        bytes
    }

    #[must_use]
    pub fn from_bytes(bytes: &[u8; Self::SIZE]) -> Self {
        let number = |index: usize| {
            let mut number = [0; 8];
            number.copy_from_slice(&bytes[8 * index..][..8]);
            u64::from_le_bytes(number)
        };
        let first = number(0);
        Self {
            version: first as u32,
            flags: (first >> 32) as u32,
            data: number(1),
            length: number(2),
            note: number(3),
            note_length: number(4),
            handles: number(5),
            handle_count: number(6),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_survive_the_round_trip() {
        let header = RecordHeader {
            version: RECORD_VERSION,
            flags: RecordHeader::PEEK,
            data: 0x1_0000_0001,
            length: 2,
            note: 3 << 40,
            note_length: 4,
            handles: u64::MAX,
            handle_count: 6,
        };
        assert_eq!(RecordHeader::from_bytes(&header.to_bytes()), header);
    }
}

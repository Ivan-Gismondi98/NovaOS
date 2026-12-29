use crate::Error;

/// Byte della descrizione di un disco.
pub const IDENTITY_BYTES: usize = 512;

/// Ciò che serve della descrizione di un disco. Due valori uguali indicano lo stesso disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub sectors: u64,
    /// Numero di serie, versione e modello.
    name: [u8; 74],
}

impl Identity {
    /// Numero breve che distingue un disco da un altro: non serve a difendersi da chi ne vuole imitare uno.
    #[must_use]
    pub fn mark(&self) -> u32 {
        self.name.iter().fold(0x811c_9dc5, |mark, byte| {
            (mark ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
        })
    }

    /// Rifiuta i dispositivi che non sono dischi, quelli senza posizioni di 48 bit e i settori diversi da 512 byte.
    pub fn read(data: &[u8; IDENTITY_BYTES]) -> Result<Self, Error> {
        const NOT_ATA: u16 = 1 << 15;
        const DMA: u16 = 1 << 8;
        const LARGE_POSITIONS: u16 = 1 << 10;
        const LARGE_SECTORS: u16 = 1 << 12;
        /// I due bit alti di alcune parole indicano se il resto ha un significato.
        const MARK: u16 = 0b11 << 14;
        const VALID: u16 = 0b01 << 14;
        let word = |index: usize| u16::from_le_bytes([data[2 * index], data[2 * index + 1]]);
        let has = |index: usize, bit: u16| word(index) & MARK == VALID && word(index) & bit != 0;
        if word(0) & NOT_ATA != 0 || word(49) & DMA == 0 || !has(83, LARGE_POSITIONS) {
            return Err(Error::Disk);
        }
        if has(106, LARGE_SECTORS) {
            return Err(Error::Format);
        }
        let sectors = (100..104)
            .rev()
            .fold(0, |value, index| value << 16 | u64::from(word(index)));
        if sectors == 0 || sectors > 1 << 48 {
            return Err(Error::Disk);
        }
        let mut name = [0; 74];
        name.copy_from_slice(&data[20..94]);
        Ok(Self { sectors, name })
    }
}

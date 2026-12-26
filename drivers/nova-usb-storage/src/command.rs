use crate::SECTOR;

/// Byte di un comando trasportato (`CBW`).
pub const COMMAND_LENGTH: usize = 31;

/// Comando SCSI con la quantità e il verso dei suoi dati.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    block: [u8; 16],
    /// Byte usati di `block`.
    size: u8,
    length: u32,
    is_read: bool,
}

impl Command {
    fn new(block: &[u8], length: u32) -> Self {
        let mut padded = [0; 16];
        padded[..block.len()].copy_from_slice(block);
        Self {
            block: padded,
            size: block.len() as u8,
            length,
            is_read: true,
        }
    }

    /// Tipo del dispositivo, da leggere con [`crate::is_disk`].
    #[must_use]
    pub fn identify() -> Self {
        const LENGTH: u8 = 36;
        Self::new(&[0x12, 0, 0, 0, LENGTH, 0], LENGTH.into())
    }

    /// Riesce se il supporto è presente e pronto.
    #[must_use]
    pub fn test() -> Self {
        Self::new(&[0; 6], 0)
    }

    /// Motivo dell'ultimo errore, da leggere con [`crate::Sense`].
    #[must_use]
    pub fn explain() -> Self {
        const LENGTH: u8 = 18;
        Self::new(&[0x03, 0, 0, 0, LENGTH, 0], LENGTH.into())
    }

    /// Dimensione, da leggere con [`crate::Capacity::read`].
    #[must_use]
    pub fn measure() -> Self {
        Self::new(&[0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0], 8)
    }

    /// Dimensione dei dischi oltre 2 TiB, da leggere con [`crate::Capacity::read_large`].
    #[must_use]
    pub fn measure_large() -> Self {
        const LENGTH: u8 = 32;
        let block = [0x9e, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, LENGTH, 0, 0];
        Self::new(&block, LENGTH.into())
    }

    /// Impostazioni, tra cui la protezione dalla scrittura: vedere [`crate::is_protected`].
    #[must_use]
    pub fn settings() -> Self {
        const LENGTH: u8 = 192;
        Self::new(&[0x1a, 0, 0x3f, 0, LENGTH, 0], LENGTH.into())
    }

    /// Rende permanenti le scritture concluse.
    #[must_use]
    pub fn flush() -> Self {
        Self::new(&[0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0)
    }

    /// Legge o scrive settori consecutivi.
    #[must_use]
    pub fn transfer(is_write: bool, sector: u64, count: u16) -> Self {
        let length = u32::from(count) * SECTOR;
        let end = sector.saturating_add(count.into());
        let command = if let (Ok(sector), Ok(_)) = (u32::try_from(sector), u32::try_from(end)) {
            // La forma breve è l'unica accettata da molti dischi piccoli.
            let mut block = [0; 10];
            block[0] = if is_write { 0x2a } else { 0x28 };
            block[2..6].copy_from_slice(&sector.to_be_bytes());
            block[7..9].copy_from_slice(&count.to_be_bytes());
            Self::new(&block, length)
        } else {
            let mut block = [0; 16];
            block[0] = if is_write { 0x8a } else { 0x88 };
            block[2..10].copy_from_slice(&sector.to_be_bytes());
            block[10..14].copy_from_slice(&u32::from(count).to_be_bytes());
            Self::new(&block, length)
        };
        Self {
            is_read: !is_write,
            ..command
        }
    }

    /// Byte dei dati che seguono.
    #[must_use]
    pub fn length(&self) -> u32 {
        self.length
    }

    /// I dati vanno dal disco al computer.
    #[must_use]
    pub fn is_read(&self) -> bool {
        self.is_read
    }

    /// Messaggio da inviare al disco. `tag` torna nella risposta, vedere [`crate::Status::read`].
    #[must_use]
    pub fn encode(&self, tag: u32) -> [u8; COMMAND_LENGTH] {
        let mut data = [0; COMMAND_LENGTH];
        data[..4].copy_from_slice(b"USBC");
        data[4..8].copy_from_slice(&tag.to_le_bytes());
        data[8..12].copy_from_slice(&self.length.to_le_bytes());
        data[12] = if self.is_read { 0x80 } else { 0 };
        data[14] = self.size;
        data[15..].copy_from_slice(&self.block);
        data
    }
}

use nova_registers::Registers;

use crate::{IDENTITY_BYTES, PAGE};

/// Byte di una richiesta, al massimo. Il formato ne consente di più, ma una richiesta lunga ritarda le altre.
pub const MAX_TRANSFER: u32 = 1 << 20;
const SECTOR: u32 = 512;

/// Posizioni nella memoria di una porta.
const RECEIVED: usize = 1024;
const TABLE: usize = 1280;
const PIECES: usize = TABLE + 0x80;
const IDENTITY: usize = 2048;

/// Comando per un disco. Tutti usano posizioni di 48 bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Chiede la descrizione del disco, che arriva nella memoria della porta.
    Identify,
    Transfer {
        is_write: bool,
        sector: u64,
        /// Al massimo [`MAX_TRANSFER`], multiplo di 512.
        length: u32,
        /// Pari.
        address: u64,
    },
    Flush,
}

impl Command {
    /// Byte trasferiti.
    fn length(&self) -> u32 {
        match self {
            Self::Identify => IDENTITY_BYTES as u32,
            Self::Transfer { length, .. } => *length,
            Self::Flush => 0,
        }
    }

    /// Messaggio per il disco (`FIS`).
    fn encode(&self) -> [u8; 20] {
        const TO_DISK: u8 = 0x27;
        const IS_COMMAND: u8 = 1 << 7;
        const POSITION: u8 = 1 << 6;
        let (code, sector) = match self {
            Self::Identify => (0xec, 0),
            Self::Transfer {
                is_write, sector, ..
            } => (if *is_write { 0x35 } else { 0x25 }, *sector),
            Self::Flush => (0xea, 0),
        };
        let mut message = [0; 20];
        message[..3].copy_from_slice(&[TO_DISK, IS_COMMAND, code]);
        let position = sector.to_le_bytes();
        message[4..7].copy_from_slice(&position[..3]);
        message[8..11].copy_from_slice(&position[3..6]);
        if matches!(self, Self::Transfer { .. }) {
            message[7] = POSITION;
            let count = (self.length() / SECTOR) as u16;
            message[12..14].copy_from_slice(&count.to_le_bytes());
        }
        message
    }
}

/// Memoria di una porta. Contiene un comando alla volta.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    memory: Registers,
    address: u64,
}

impl Slot {
    /// `address` è l'indirizzo di `memory` per il controller.
    ///
    /// # Panics
    ///
    /// Se la memoria non è una pagina intera.
    #[must_use]
    pub fn new(memory: Registers, address: u64) -> Self {
        assert!(memory.length() == PAGE && address.is_multiple_of(PAGE as u64));
        Self { memory, address }
    }

    /// Indirizzi per [`crate::Port::receive`].
    #[must_use]
    pub fn addresses(&self) -> [u64; 2] {
        [self.address, self.address + RECEIVED as u64]
    }

    /// Scrive un comando, che la porta non deve avere in corso.
    pub fn prepare(&self, command: &Command) {
        /// Lunghezza del messaggio, in parole di 32 bit.
        const WORDS: u32 = 5;
        const WRITE: u32 = 1 << 6;
        let address = match command {
            Command::Identify => {
                // Una risposta mancante non deve sembrare quella precedente.
                self.memory.write_bytes(IDENTITY, &[0; IDENTITY_BYTES]);
                self.address + IDENTITY as u64
            }
            Command::Transfer { address, .. } => *address,
            Command::Flush => 0,
        };
        let length = command.length();
        assert!(length <= MAX_TRANSFER, "trasferimento troppo lungo");
        self.memory.write_bytes(TABLE, &command.encode());
        if length > 0 {
            self.memory.write_u64(PIECES, address);
            self.memory.write(PIECES + 8, 0_u32);
            self.memory.write(PIECES + 12, length - 1);
        }
        let is_write = matches!(command, Command::Transfer { is_write: true, .. });
        let direction = if is_write { WRITE } else { 0 };
        let pieces = u32::from(length > 0) << 16;
        self.memory.write(0, WORDS | direction | pieces);
        self.memory.write(4, 0_u32);
        self.memory.write_u64(8, self.address + TABLE as u64);
    }

    /// Vero se l'ultimo comando ha trasferito tutti i suoi byte.
    #[must_use]
    pub fn is_complete(&self, command: &Command) -> bool {
        self.memory.read::<u32>(4) == command.length()
    }

    /// Descrizione ricevuta dopo [`Command::Identify`].
    #[must_use]
    pub fn identity(&self) -> [u8; IDENTITY_BYTES] {
        let mut data = [0; IDENTITY_BYTES];
        self.memory.read_bytes(IDENTITY, &mut data);
        data
    }
}

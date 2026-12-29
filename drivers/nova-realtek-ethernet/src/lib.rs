//! Schede di rete Realtek, le più comuni nei computer da casa: RTL8139C+, RTL8169 e RTL8168, chiamata anche 8111.
//!
//! Hanno registri e code quasi uguali. Il crate usa una coda per direzione, senza le funzioni che alleggeriscono il
//! processore. Non attende e non chiede memoria: entrambe le cose spettano al driver.

#![no_std]

mod queue;

use nova_registers::Registers;
pub use queue::{Incoming, Outgoing};

pub const VENDOR: u16 = 0x10ec;
/// Schede previste: 8139, 8169 in due numeri, 8101 dei portatili e 8168 in due numeri.
pub const DEVICES: [u16; 6] = [FAST, 0x8167, 0x8169, 0x8136, 0x8161, 0x8168];
/// Descrizioni in ogni coda.
pub const COUNT: usize = 64;
/// Byte per ogni pacchetto.
pub const SLOT: usize = 2048;
/// Memoria di una coda: descrizioni e poi pacchetti.
pub const QUEUE_LENGTH: usize = 4096 + COUNT * SLOT;
/// Byte in fondo a ogni pacchetto ricevuto, da ignorare.
const CHECKSUM: usize = 4;

const FAST: u16 = 0x8139;
/// Dalla prima versione della 8139 con le code usate qui.
const FIRST_REVISION: u8 = 0x20;

/// Byte dei registri usati.
const REGISTERS: usize = 0x100;

const ADDRESS: usize = 0x00;
const GROUPS: usize = 0x08;
const TRANSMIT_QUEUE: usize = 0x20;
const URGENT_QUEUE: usize = 0x28;
const COMMAND: usize = 0x37;
const ENABLED_INTERRUPTS: usize = 0x3c;
const CAUSES: usize = 0x3e;
const TRANSMIT: usize = 0x40;
const RECEIVE: usize = 0x44;
const LOCK: usize = 0x50;
const MODE: usize = 0xe0;
const RECEIVE_QUEUE: usize = 0xe4;

const RESET: u8 = 1 << 4;
const ENABLED: u8 = 1 << 3 | 1 << 2;

/// Interrupt per la modifica del cavo.
const LINK_CHANGED: u16 = 1 << 5;

/// Ciò che distingue le schede.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    /// 8139C+, da 100 Mb/s.
    Fast,
    /// 8169 e 8110, collegate al bus PCI.
    Old,
    /// 8101 e 8168 fino alla versione F.
    Express,
    /// 8168 dalla versione G.
    New,
}

/// Scheda, raggiunta dai suoi registri. L'uso previsto è [`Self::stop`], [`Self::reset`] e poi [`Self::start`],
/// ciascuna quando la precedente è conclusa.
#[derive(Clone, Copy, Debug)]
pub struct Card {
    registers: Registers,
    family: Family,
    /// Versione dichiarata dalla scheda.
    version: u32,
}

impl Card {
    /// `device` e `revision` sono quelli della configurazione PCI. `None` se la scheda non è tra quelle previste.
    #[must_use]
    pub fn new(registers: Registers, device: u16, revision: u8) -> Option<Self> {
        if registers.length() < REGISTERS || !DEVICES.contains(&device) {
            return None;
        }
        let version = registers.read::<u32>(TRANSMIT) >> 20 & 0x7cf;
        let family = match device {
            FAST if revision < FIRST_REVISION => return None,
            FAST => Family::Fast,
            _ => match version & 0x7c8 {
                0x4c0 | 0x500..0x600 => Family::New,
                0x000 | 0x040 | 0x100 | 0x180 => Family::Old,
                _ => Family::Express,
            },
        };
        Some(Self {
            registers,
            family,
            version,
        })
    }

    /// Regioni PCI in cui cercare i registri: vale la prima che si trova in memoria.
    pub const REGIONS: [u8; 2] = [1, 2];

    /// Interrompe interrupt e pacchetti.
    pub fn stop(&self) {
        self.registers.write(ENABLED_INTERRUPTS, 0_u16);
        self.registers.write(RECEIVE, 0_u32);
        self.registers.write(COMMAND, 0_u8);
    }

    /// Riporta la scheda allo stato iniziale. Lascia anche la memoria che stava usando.
    pub fn reset(&self) {
        self.registers.write(COMMAND, RESET);
    }

    #[must_use]
    pub fn is_reset(&self) -> bool {
        self.registers.read::<u8>(COMMAND) & RESET == 0
    }

    /// Indirizzo della scheda, letto dalla memoria permanente durante il ripristino.
    #[must_use]
    pub fn address(&self) -> [u8; 6] {
        let low = self.registers.read::<u32>(ADDRESS).to_le_bytes();
        let [fifth, sixth, ..] = self.registers.read::<u32>(ADDRESS + 4).to_le_bytes();
        [low[0], low[1], low[2], low[3], fifth, sixth]
    }

    /// Avvia la ricezione e l'invio, con le memorie delle code agli indirizzi indicati. Gli interrupt arrivano da
    /// [`Self::acknowledge`] in poi.
    pub fn start(&self, receive: u64, transmit: u64) {
        const UNLOCKED: u8 = 0xc0;
        /// Le richieste al bus sono lunghe quanto possibile, l'intervallo tra due pacchetti è quello normale.
        const SENDING: u32 = 7 << 8 | 3 << 24;
        const LONG_READS: u32 = 7 << 8;
        /// Per questa scheda, per un gruppo e per tutti.
        const ACCEPT: u32 = 1 << 1 | 1 << 2 | 1 << 3;
        let registers = &self.registers;
        registers.write(ENABLED_INTERRUPTS, 0_u16);
        registers.write(LOCK, UNLOCKED);
        match self.family {
            // Nuove code in entrambe le direzioni, con indirizzi di 64 bit. Va scritto prima dei loro indirizzi.
            Family::Fast => registers.write(MODE, 0x1b_u16),
            Family::Old => registers.write(MODE, 1_u16 << 3),
            Family::Express | Family::New => registers.write(MODE, 0_u16),
        }
        if self.family != Family::Fast {
            /// Interrupt appena c'è un pacchetto, e dimensione massima di quelli ricevuti.
            const DELAY: usize = 0xe2;
            const MOST: usize = 0xda;
            registers.write(DELAY, 0_u16);
            registers.write(MOST, SLOT as u16);
        }
        if self.family == Family::New {
            /// Dopo il ripristino queste schede non ricevono finché non lo si permette.
            const BLOCKED: u32 = 1 << 19;
            const OTHER: usize = 0xf0;
            let known: u32 = registers.read(OTHER);
            registers.write(OTHER, known & !BLOCKED);
        }
        registers.write_u64(URGENT_QUEUE, 0);
        // La metà alta per prima: alcune versioni leggono l'indirizzo quando arriva l'altra.
        for (queue, address) in [(TRANSMIT_QUEUE, transmit), (RECEIVE_QUEUE, receive)] {
            registers.write(queue + 4, (address >> 32) as u32);
            registers.write(queue, address as u32);
        }
        registers.write(LOCK, 0_u8);
        // Tutti gli indirizzi di gruppo.
        registers.write_u64(GROUPS, u64::MAX);
        registers.write(COMMAND, ENABLED);
        let (automatic, receiving) = self.settings();
        registers.write(TRANSMIT, SENDING | automatic);
        registers.write(RECEIVE, receiving | LONG_READS | ACCEPT);
    }

    /// Impostazioni di invio e ricezione che dipendono dalla versione.
    fn settings(&self) -> (u32, u32) {
        const AUTOMATIC: u32 = 1 << 7;
        const WHOLE_PACKET: u32 = 7 << 13;
        const EARLY_INTERRUPT: u32 = 1 << 15;
        const MANY: u32 = 1 << 14;
        const NOT_EARLY: u32 = 1 << 11;
        match self.family {
            Family::Fast | Family::Old => (0, WHOLE_PACKET),
            Family::New => (AUTOMATIC, EARLY_INTERRUPT | MANY | NOT_EARLY),
            Family::Express => match self.version & 0x7c8 {
                // 8168B e prime 8101.
                0x240 | 0x340 | 0x300 | 0x380 => (0, WHOLE_PACKET),
                // 8168C.
                0x3c0 | 0x3c8 => (0, EARLY_INTERRUPT | MANY),
                // 8168E nell'ultima versione, 8168F e 8411.
                0x2c8 | 0x480 | 0x488 => (AUTOMATIC, EARLY_INTERRUPT | MANY),
                _ => (0, EARLY_INTERRUPT),
            },
        }
    }

    /// Conferma gli avvisi ricevuti e permette i successivi. Va chiamata prima di cercare pacchetti. Vero se il cavo può
    /// essere cambiato.
    pub fn acknowledge(&self) -> bool {
        /// Pacchetti ricevuti, persi o inviati, con o senza errori.
        const PACKETS: u16 = 0x5f;
        let causes: u16 = self.registers.read(CAUSES);
        self.registers.write(CAUSES, causes);
        self.registers
            .write(ENABLED_INTERRUPTS, PACKETS | LINK_CHANGED);
        causes & LINK_CHANGED != 0
    }

    #[must_use]
    pub fn is_connected(&self) -> bool {
        if self.family == Family::Fast {
            const DISCONNECTED: u8 = 1 << 2;
            return self.registers.read::<u8>(0x58) & DISCONNECTED == 0;
        }
        const CONNECTED: u8 = 1 << 1;
        self.registers.read::<u8>(0x6c) & CONNECTED != 0
    }

    /// Riaccende il circuito che usa il cavo e gli fa concordare la velocità con l'altro capo. Serve se il cavo risulta
    /// scollegato: un altro sistema può averlo lasciato spento.
    pub fn negotiate(&self) {
        /// Velocità automatica, da concordare subito.
        const AUTOMATIC: u32 = 1 << 12 | 1 << 9;
        const WRITE: u32 = 1 << 31;
        match self.family {
            Family::Fast => self.registers.write(0x62, AUTOMATIC as u16),
            Family::Old | Family::Express => self.registers.write(0x60, WRITE | AUTOMATIC),
            Family::New => {
                /// Primo registro del circuito tra quelli raggiungibili da qui.
                const FIRST: u32 = 0xa400;
                self.registers.write(0xb8, WRITE | FIRST << 15 | AUTOMATIC);
            }
        }
    }

    /// Fa inviare i pacchetti aggiunti alla coda.
    pub fn send(&self) {
        const NORMAL: u8 = 1 << 6;
        let register = if self.family == Family::Fast {
            0xd9
        } else {
            0x38
        };
        self.registers.write(register, NORMAL);
    }
}

#[cfg(test)]
mod tests;

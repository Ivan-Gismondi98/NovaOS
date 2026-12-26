use nova_registers::Registers;

use crate::{ENTRIES, Error, PAGE};

/// Posizioni dei registri.
const CAPABILITIES: usize = 0x00;
const CONFIGURATION: usize = 0x14;
const STATUS: usize = 0x1c;
const ADMIN_SIZES: usize = 0x24;
const ADMIN_SUBMISSIONS: usize = 0x28;
const ADMIN_COMPLETIONS: usize = 0x30;
const DOORBELLS: usize = 0x1000;

/// Configurazione (`CC`): attivo, richieste da 64 byte (2^6), risposte da 16 (2^4). I campi a zero indicano pagine
/// da 4096 byte e i comandi NVM.
const ENABLE: u32 = 1;
const ENTRY_SIZES: u32 = 6 << 16 | 4 << 20;
const SHUTDOWN: u32 = 1 << 14;

/// Stato (`CSTS`).
const READY: u32 = 1;
const FATAL: u32 = 1 << 1;
const SHUTDOWN_MASK: u32 = 3 << 2;
const SHUTDOWN_DONE: u32 = 2 << 2;
/// Letto da un dispositivo che non risponde più.
const MISSING: u32 = u32::MAX;

/// Registri di un controller compatibile.
#[derive(Clone, Copy, Debug)]
pub struct Controller {
    registers: Registers,
    capabilities: u64,
}

impl Controller {
    pub fn new(registers: Registers) -> Result<Self, Error> {
        if registers.length() < DOORBELLS + 16 {
            return Err(Error::Registers);
        }
        let controller = Self {
            registers,
            capabilities: registers.read_u64(CAPABILITIES),
        };
        let bits = |first: u32, count: u32| controller.capabilities >> first & ((1 << count) - 1);
        // Posti delle code meno uno, comandi NVM, dimensione minima delle pagine.
        let has_places = bits(0, 16) + 1 >= u64::from(ENTRIES);
        let has_commands = bits(37, 1) == 1;
        let has_pages = bits(48, 4) == 0;
        // Avvisi per la coda 1, l'ultima usata.
        let fits = DOORBELLS + 4 * controller.stride() <= registers.length();
        if controller.capabilities == u64::MAX || !(has_places && has_commands && has_pages) {
            Err(Error::Capabilities)
        } else if !fits {
            Err(Error::Registers)
        } else {
            Ok(controller)
        }
    }

    /// Tempo massimo, in millisecondi, per attivarsi e per fermarsi (`CAP.TO`).
    #[must_use]
    pub fn timeout(&self) -> u32 {
        // Alcuni dischi dichiarano zero.
        500 * (self.capabilities >> 24 & 0xff).max(1) as u32
    }

    /// Distanza in byte tra due registri di avviso.
    fn stride(&self) -> usize {
        4 << (self.capabilities >> 32 & 0xf)
    }

    /// Registro da scrivere dopo aver aggiunto richieste alla coda, e quello dopo averne letto le risposte.
    pub(crate) fn doorbells(&self, queue: u16) -> [usize; 2] {
        let first = DOORBELLS + 2 * usize::from(queue) * self.stride();
        [first, first + self.stride()]
    }

    pub(crate) fn registers(&self) -> Registers {
        self.registers
    }

    pub fn disable(&self) {
        let configuration: u32 = self.registers.read(CONFIGURATION);
        self.registers.write(CONFIGURATION, configuration & !ENABLE);
    }

    /// Attiva il controller, che deve essere fermo, con le code di amministrazione agli indirizzi indicati.
    pub fn enable(&self, submissions: u64, completions: u64) {
        debug_assert!(submissions.is_multiple_of(PAGE as u64));
        debug_assert!(completions.is_multiple_of(PAGE as u64));
        let last = u32::from(ENTRIES - 1);
        self.registers.write(ADMIN_SIZES, last << 16 | last);
        self.registers.write_u64(ADMIN_SUBMISSIONS, submissions);
        self.registers.write_u64(ADMIN_COMPLETIONS, completions);
        self.registers.write(CONFIGURATION, ENTRY_SIZES | ENABLE);
    }

    /// Vero se il controller accetta richieste. Un errore indica che va ripristinato.
    pub fn is_ready(&self) -> Result<bool, Error> {
        let status: u32 = self.registers.read(STATUS);
        if status == MISSING || status & FATAL != 0 {
            return Err(Error::Response);
        }
        Ok(status & READY != 0)
    }

    /// Avvisa il disco che non riceverà altre richieste, così può mettere al sicuro ciò che conserva in memoria.
    pub fn shut_down(&self) {
        self.registers
            .write(CONFIGURATION, ENTRY_SIZES | ENABLE | SHUTDOWN);
    }

    /// Vero quando [`Self::shut_down`] è concluso, o non si concluderà mai.
    #[must_use]
    pub fn is_shut_down(&self) -> bool {
        let status: u32 = self.registers.read(STATUS);
        status == MISSING || status & FATAL != 0 || status & SHUTDOWN_MASK == SHUTDOWN_DONE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::tests::memory;

    /// Come il controller simulato da QEMU: 2048 posti, 7,5 secondi, comandi NVM.
    const TYPICAL: u64 = 2047 | 1 << 16 | 15 << 24 | 1 << 37;

    fn open(capabilities: u64, length: usize) -> Result<Controller, Error> {
        let registers = memory(length);
        registers.write_u64(CAPABILITIES, capabilities);
        Controller::new(registers)
    }

    #[test]
    fn incompatible_controllers_are_refused() {
        assert!(open(TYPICAL, 0x2000).is_ok());
        let places = TYPICAL & !0xffff;
        for (capabilities, length, error) in [
            (TYPICAL, 0x1000, Error::Registers),
            // Registri di avviso oltre la fine della regione.
            (TYPICAL | 15 << 32, 0x2000, Error::Registers),
            (u64::MAX, 0x2000, Error::Capabilities),
            (0, 0x2000, Error::Capabilities),
            (TYPICAL & !(1 << 37), 0x2000, Error::Capabilities),
            (TYPICAL | 1 << 48, 0x2000, Error::Capabilities),
            (places | u64::from(ENTRIES - 2), 0x2000, Error::Capabilities),
        ] {
            assert_eq!(open(capabilities, length).err(), Some(error));
        }
        assert!(open(places | u64::from(ENTRIES - 1), 0x2000).is_ok());
    }

    #[test]
    fn timeout_and_doorbells_follow_the_capabilities() {
        let controller = open(TYPICAL, 0x2000).unwrap();
        assert_eq!(controller.timeout(), 7500);
        assert_eq!(controller.doorbells(0), [0x1000, 0x1004]);
        assert_eq!(controller.doorbells(1), [0x1008, 0x100c]);
        let wide = open(TYPICAL & !(0xff << 24) | 2 << 32, 0x2000).unwrap();
        assert_eq!(wide.timeout(), 500);
        assert_eq!(wide.doorbells(1), [0x1020, 0x1030]);
    }

    #[test]
    fn a_broken_controller_is_noticed() {
        let controller = open(TYPICAL, 0x2000).unwrap();
        let registers = controller.registers();
        controller.enable(0x1000, 0x2000);
        assert_eq!(registers.read::<u32>(CONFIGURATION), 0x46_0001);
        assert_eq!(registers.read::<u32>(ADMIN_SIZES), 0x3f_003f);
        for (status, expected) in [
            (0, Ok(false)),
            (READY, Ok(true)),
            (READY | FATAL, Err(Error::Response)),
            (MISSING, Err(Error::Response)),
        ] {
            registers.write(STATUS, status);
            assert_eq!(controller.is_ready(), expected);
        }
        for (status, expected) in [
            (READY, false),
            (READY | 1 << 2, false),
            (READY | 2 << 2, true),
            (MISSING, true),
        ] {
            registers.write(STATUS, status);
            assert_eq!(controller.is_shut_down(), expected);
        }
        controller.disable();
        assert_eq!(registers.read::<u32>(CONFIGURATION) & ENABLE, 0);
    }
}

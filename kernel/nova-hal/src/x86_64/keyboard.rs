//! Porte del controller PS/2, che non ha registri in memoria né accesso alla RAM.

use super::port;

const DATA: u16 = 0x60;
/// In lettura lo stato.
const COMMAND: u16 = 0x64;

/// Comandi consentiti: impostazioni, prove e avvio dei due dispositivi, e byte per il mouse. Gli altri agiscono sulle
/// linee del processore, compresa quella che riavvia il computer.
const ALLOWED: [u8; 10] = [0x20, 0x60, 0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xad, 0xae, 0xd4];

/// Controller 8042, o ciò che ne prende il posto nei portatili.
#[derive(Clone, Copy, Debug)]
pub struct KeyboardController(());

impl KeyboardController {
    #[must_use]
    pub fn detect() -> Option<Self> {
        let controller = Self(());
        // Dove non c'è nulla ogni bit vale uno.
        (controller.status() != 0xff).then_some(controller)
    }

    #[must_use]
    pub fn status(self) -> u8 {
        // SAFETY: leggere lo stato non ha effetti.
        unsafe { port::read(COMMAND) }
    }

    /// Prossimo byte della tastiera o del mouse.
    #[must_use]
    pub fn read(self) -> u8 {
        // SAFETY: il controller non raggiunge la memoria: la lettura toglie al massimo un byte in arrivo.
        unsafe { port::read(DATA) }
    }

    pub fn write(self, value: u8) {
        // SAFETY: il byte completa un comando consentito o arriva alla tastiera, che non raggiungono la memoria.
        unsafe { port::write(DATA, value) };
    }

    /// Falso se il comando non è consentito.
    #[must_use]
    pub fn command(self, value: u8) -> bool {
        let is_allowed = ALLOWED.contains(&value);
        if is_allowed {
            // SAFETY: nessuno di questi comandi agisce sul processore o sulla memoria.
            unsafe { port::write(COMMAND, value) };
        }
        is_allowed
    }
}

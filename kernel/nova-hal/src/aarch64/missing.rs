//! Ciò che la HAL offre su x86-64 e non ancora su ARM64.
//!
//! I nomi esistono perché il kernel è uno solo. Dove l'interfaccia prevede l'assenza, la risposta è «assente»;
//! altrimenti usarli ferma il kernel con un messaggio. Nessuna funzione finge di riuscire.

use crate::{BoardDate, SleepRegisters};

pub(super) fn stop(what: &str) -> ! {
    panic!("non ancora disponibile su ARM64: {what}")
}

const SUSPENSION: &str = "sospensione";

// Dispositivi dei PC, che un computer ARM64 non ha: questi valori non possono esistere.

#[derive(Clone, Copy, Debug)]
pub enum KeyboardController {}

impl KeyboardController {
    #[must_use]
    pub fn detect() -> Option<Self> {
        None
    }

    #[must_use]
    pub fn status(self) -> u8 {
        match self {}
    }

    #[must_use]
    pub fn read(self) -> u8 {
        match self {}
    }

    pub fn write(self, _value: u8) {
        match self {}
    }

    #[must_use]
    pub fn command(self, _value: u8) -> bool {
        match self {}
    }
}

#[derive(Clone, Copy, Debug)]
pub enum DevicePorts {}

impl DevicePorts {
    /// # Safety
    ///
    /// Nessuna condizione.
    #[must_use]
    pub unsafe fn new() -> Option<Self> {
        None
    }

    #[must_use]
    pub fn read(self, _port: u16, _width: u16) -> u32 {
        match self {}
    }

    pub fn write(self, _port: u16, _width: u16, _value: u32) {
        match self {}
    }
}

#[derive(Debug)]
pub enum PciPorts {}

impl PciPorts {
    /// # Safety
    ///
    /// Nessuna condizione.
    #[must_use]
    pub unsafe fn detect() -> Option<Self> {
        None
    }

    #[must_use]
    pub fn read(&mut self, _bus: u8, _device: u8, _function: u8, _offset: u16) -> u32 {
        match *self {}
    }

    /// # Safety
    ///
    /// Nessuna condizione.
    pub unsafe fn write(
        &mut self,
        _bus: u8,
        _device: u8,
        _function: u8,
        _offset: u16,
        _value: u32,
    ) {
        match *self {}
    }
}

// Orologio della scheda madre.

/// Serve solo dopo la sospensione: la data all'avvio arriva dal loader.
#[must_use]
pub fn board_date() -> Option<BoardDate> {
    None
}

// Sospensione.

/// # Safety
///
/// Nessuna condizione: ferma il kernel.
pub unsafe fn sleep(_registers: SleepRegisters) {
    stop(SUSPENSION)
}

/// # Safety
///
/// Nessuna condizione: ferma il kernel.
pub unsafe fn leave_processor() -> ! {
    stop(SUSPENSION)
}

/// # Safety
///
/// Nessuna condizione: ferma il kernel.
pub unsafe fn resume_processor(_index: usize) {
    stop(SUSPENSION)
}

#[must_use]
pub fn is_virtual_machine() -> bool {
    stop(SUSPENSION)
}

#[must_use]
pub fn protected_entry(_page: u64) -> u64 {
    stop(SUSPENSION)
}

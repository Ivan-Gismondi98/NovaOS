//! Dischi SATA: controller AHCI, comandi e descrizione del disco.
//!
//! Il crate non dipende dal sistema: riceve registri e memoria già accessibili, e non attende mai. Il disco può
//! essere guasto, quindi le sue risposte si controllano prima dell'uso. I nomi tra parentesi sono quelli
//! delle specifiche AHCI e ATA.

#![no_std]

mod command;
mod controller;
mod identity;
mod port;

pub use command::{Command, MAX_TRANSFER, Slot};
pub use controller::Controller;
pub use identity::{IDENTITY_BYTES, Identity};
pub use port::{Kind, Outcome, Port};

/// Memoria di ogni porta: elenco dei comandi, risposte, comando e descrizione del disco.
pub const PAGE: usize = 4096;

/// Classe e sottoclasse PCI dei controller SATA, e il valore che indica questa interfaccia.
pub const CLASS: u8 = 0x01;
pub const SUBCLASS: u8 = 0x06;
pub const INTERFACE: u8 = 0x01;
/// Regione con i registri.
pub const REGION: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Registri troppo corti.
    Registers,
    /// Il controller non usa indirizzi di 64 bit.
    Capabilities,
    /// Il dispositivo non è un disco utilizzabile.
    Disk,
    /// I settori non sono da 512 byte.
    Format,
}

impl Error {
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Registers => "registri SATA troppo corti",
            Self::Capabilities => "controller SATA non compatibile",
            Self::Disk => "disco SATA non compatibile",
            Self::Format => "formato dei settori SATA non supportato",
        }
    }
}

#[cfg(test)]
mod tests;

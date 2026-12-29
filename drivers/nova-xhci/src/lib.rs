//! Controller USB xHCI: registri, code e descrizioni dei dispositivi collegati.
//!
//! Il crate non dipende dal sistema: riceve registri e memoria già accessibili, e non attende mai. I nomi tra
//! parentesi sono quelli della specifica xHCI 1.2.

#![no_std]

mod context;
mod controller;
mod location;
mod ring;
mod work;

pub use context::{Channel, Contexts, Place, Speed, address_of};
pub use controller::{Controller, Port, Structures};
pub use location::Location;
pub use ring::{EventRing, Reader, Ring};
pub use work::{Command, Event, Outcome, Task, Work};

/// Classe PCI dei controller USB, e valore che indica xHCI tra le loro interfacce.
pub const CLASS: u8 = 0x0c;
pub const SUBCLASS: u8 = 0x03;
pub const INTERFACE: u8 = 0x30;

/// Byte di una pagina, l'unica dimensione usata.
pub const PAGE: usize = 4096;

/// Motivo per cui il controller non si può usare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Mancano alcuni registri.
    Registers,
    /// Il controller non accetta pagine da 4096 byte o indirizzi di 64 bit.
    Capabilities,
    /// Il controller si è fermato o non risponde più.
    Failed,
}

impl Error {
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Registers => "registri xHCI troppo corti",
            Self::Capabilities => "controller xHCI non compatibile",
            Self::Failed => "il controller xHCI si è fermato",
        }
    }
}

#[cfg(test)]
mod tests;

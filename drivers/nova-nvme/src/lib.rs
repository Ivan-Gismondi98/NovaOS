//! Dischi NVMe: registri del controller, comandi, code e descrizioni.
//!
//! Il crate non dipende dal sistema: riceve registri e memoria già accessibili, e non attende mai. Il disco può
//! essere guasto, quindi le sue risposte si controllano prima dell'uso. I nomi tra parentesi sono quelli
//! della specifica NVM Express.

#![no_std]

mod command;
mod controller;
mod identify;
mod queue;

pub use command::{Command, MAX_TRANSFER, list_entries};
pub use controller::Controller;
pub use identify::{ControllerData, IDENTIFY_BYTES, Namespace, first_namespace};
pub use queue::{Completion, ENTRIES, Queue};

/// Pagina di memoria usata dal disco. Le code e l'elenco delle pagine ne occupano una ciascuno.
pub const PAGE: usize = 4096;

/// Classe e sottoclasse PCI dei dischi NVMe, e il valore che indica questa interfaccia.
pub const CLASS: u8 = 0x01;
pub const SUBCLASS: u8 = 0x08;
pub const INTERFACE: u8 = 0x02;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Registri troppo corti.
    Registers,
    /// Il controller non accetta le pagine, i comandi o le code necessarie.
    Capabilities,
    /// Non c'è nessuno spazio di dati attivo.
    NoNamespace,
    /// I settori non sono da 512 o 4096 byte, oppure contengono altre informazioni.
    Format,
    /// Il disco ha restituito dati incoerenti: va ripristinato.
    Response,
}

impl Error {
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Registers => "registri NVMe troppo corti",
            Self::Capabilities => "controller NVMe non compatibile",
            Self::NoNamespace => "nessuno spazio di dati NVMe",
            Self::Format => "formato dei settori NVMe non supportato",
            Self::Response => "risposta NVMe incoerente",
        }
    }
}

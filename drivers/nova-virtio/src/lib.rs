//! Dispositivi virtuali VirtIO 1.x collegati al bus PCI.
//!
//! Il crate non dipende dal sistema: riceve registri e memoria già accessibili. Il dispositivo può
//! essere guasto, quindi le sue risposte si controllano prima dell'uso.

#![no_std]

mod layout;
mod queue;
mod registers;
mod transport;

pub use layout::{Layout, Location};
pub use queue::{Buffer, Completed, MAX_QUEUE_SIZE, QUEUE_BYTES, Queue};
pub use registers::Registers;
pub use transport::{Notifier, Transport};

/// Produttore di tutti i dispositivi VirtIO.
pub const VENDOR: u16 = 0x1af4;
/// Il codice PCI di un dispositivo VirtIO 1.x è questo più il tipo.
pub const FIRST_DEVICE: u16 = 0x1040;

/// Tipi di dispositivo.
pub mod kind {
    pub const NETWORK: u16 = 1;
    pub const BLOCK: u16 = 2;
    pub const RANDOM: u16 = 4;
    pub const GRAPHICS: u16 = 16;
    pub const INPUT: u16 = 18;
    pub const SOUND: u16 = 25;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Registri assenti, troppo corti o in una regione non disponibile.
    Layout,
    /// Il dispositivo non completa il ripristino.
    Reset,
    /// Il dispositivo non accetta le funzioni necessarie.
    Features,
    /// La coda non esiste o è troppo piccola.
    Queue,
    /// Il dispositivo ha restituito dati incoerenti: va ripristinato.
    Response,
}

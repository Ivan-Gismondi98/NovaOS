//! Cuffie, casse e microfoni USB della classe audio 1.0: descrizione, richieste e suono.
//!
//! Il crate non dipende dal sistema. Le descrizioni arrivano da dispositivi sconosciuti e possono contenere qualunque
//! valore.

#![no_std]
#![forbid(unsafe_code)]

mod format;
mod function;
mod pace;
mod request;

pub use format::{Assembler, Format, Packer};
pub use function::{Control, Function, Stream};
pub use pace::Pace;
pub use request::{read_highest_volume, select, set_mute, set_rate, set_volume};

/// Classe dei dispositivi audio.
pub const CLASS: u8 = 1;

#[cfg(test)]
mod tests;

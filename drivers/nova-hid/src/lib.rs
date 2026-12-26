//! Tastiere e mouse che descrivono da soli i propri dati, come prevede lo standard USB HID.
//!
//! Il dispositivo invia rapporti: gruppi di valori la cui posizione è indicata da una descrizione. [`Device`] la
//! legge, poi traduce ogni rapporto negli eventi di `nova-input`. Descrizione e rapporti arrivano da fuori e
//! possono contenere qualunque valore.

#![no_std]
#![forbid(unsafe_code)]

mod description;
mod state;

pub use description::Error;
pub use state::{Device, Output};

/// Byte di un rapporto, al massimo.
pub const MAX_REPORT: usize = 256;

#[cfg(test)]
mod tests;

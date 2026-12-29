//! Controller USB 2.0 EHCI: registri, elenchi dei trasferimenti e porte.
//!
//! Il controller riceve gli stessi lavori e comandi di uno xHCI, dalle stesse code, e ne restituisce gli stessi avvisi:
//! chi lo usa non deve distinguerli. Ciò che uno xHCI fa da sé, come assegnare gli indirizzi, qui lo fa [`Engine`], che
//! va chiamato spesso perché questi controller di rado possono avvisare. Il crate non dipende dal sistema: riceve
//! registri e memoria già accessibili, e non attende mai. I nomi tra parentesi sono quelli della specifica EHCI 1.0.

#![no_std]

mod controller;
mod engine;
mod queue;
mod schedule;

pub use controller::{Controller, INTERFACE};
pub use engine::{Area, Engine, MAX_CHANNELS, MAX_EVENTS, MEMORY};
pub use queue::Channel;

#[cfg(test)]
mod tests;

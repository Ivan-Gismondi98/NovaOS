//! Controller USB 1.1 OHCI: registri, elenchi dei trasferimenti e porte.
//!
//! Comandi e lavori li esegue [`Engine`], allo stesso modo di uno xHCI. Il crate non dipende dal sistema: riceve registri
//! e memoria già accessibili, e non attende mai. I nomi tra parentesi sono quelli della specifica OpenHCI 1.0a.

#![no_std]

mod controller;
mod host;
mod queue;

pub use controller::{Controller, INTERFACE};
pub use host::{Engine, MEMORY, Ohci};
pub use queue::OhciQueue;

#[cfg(test)]
mod tests;

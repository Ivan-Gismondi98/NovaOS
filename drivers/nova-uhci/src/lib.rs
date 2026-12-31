//! Controller USB 1.1 UHCI: registri, elenchi dei trasferimenti e porte.
//!
//! Comandi e lavori li esegue [`Engine`], allo stesso modo di uno xHCI. Il crate non dipende dal sistema: riceve memoria già
//! accessibile e un modo di usare i registri, che qui non sono in memoria, e non attende mai. I nomi tra parentesi sono
//! quelli della specifica UHCI 1.1.

#![no_std]

mod controller;
mod host;
mod queue;

pub use controller::{Controller, INTERFACE, Ports};
pub use host::{Engine, MEMORY, Uhci};
pub use queue::UhciQueue;

#[cfg(test)]
mod tests;

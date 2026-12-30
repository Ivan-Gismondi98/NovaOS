//! Controller USB 2.0 EHCI: registri, elenchi dei trasferimenti e porte.
//!
//! Comandi e lavori li esegue [`Engine`], allo stesso modo di uno xHCI. Il crate non dipende dal sistema: riceve registri
//! e memoria già accessibili, e non attende mai. I nomi tra parentesi sono quelli della specifica EHCI 1.0.

#![no_std]

mod controller;
mod host;
mod queue;
mod schedule;

pub use controller::{Controller, INTERFACE};
pub use host::{Ehci, Engine, MEMORY};
pub use queue::EhciQueue;

#[cfg(test)]
mod tests;

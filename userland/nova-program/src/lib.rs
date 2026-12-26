//! Ambiente di un programma: ciò che riceve da chi lo avvia e i file che può usare.
//!
//! La libreria standard di Rust lo usa per i programmi ordinari. **Interfaccia provvisoria.**

#![no_std]
#![forbid(unsafe_code)]

pub mod files;
pub mod startup;

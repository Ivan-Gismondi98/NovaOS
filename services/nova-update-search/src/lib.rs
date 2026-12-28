//! Ricerca giornaliera delle nuove versioni del sistema: quando cercare e che cosa conservare. Le regole si provano
//! anche su Linux.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
pub mod command;
pub mod control;
pub mod saved;

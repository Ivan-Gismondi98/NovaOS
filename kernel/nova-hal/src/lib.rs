//! Accesso all'hardware per il kernel di NOVA OS.
//!
//! Qui sta il codice che dipende dal processore; il kernel usa solo i nomi esportati da questo
//! file, uguali per ogni architettura. Oggi esiste soltanto x86-64.

#![no_std]

#[cfg(target_arch = "x86_64")]
mod x86_64;
#[cfg(target_arch = "x86_64")]
pub use x86_64::{SerialPort, exit_emulator, halt};

#[cfg(not(target_arch = "x86_64"))]
compile_error!("nova-hal supporta solo x86-64");

/// Esito di una prova, comunicato all'emulatore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failure,
}

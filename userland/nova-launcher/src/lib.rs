//! Applicazioni sul disco e loro avvio.
//!
//! Un'applicazione è una cartella con [`MANIFEST`] e [`PROGRAM`]. Il manifesto dice che cosa vorrebbe
//! usare; che cosa può usare davvero lo decide il servizio dei permessi, e l'avvio consegna soltanto
//! quello.

#![forbid(unsafe_code)]

mod application;
#[cfg(target_os = "nova")]
mod launch;

pub use application::{Application, INSTALLED, OpenError, SYSTEM};
#[cfg(target_os = "nova")]
pub use launch::{DISPLAY_MEMORY, audio_access, command, display_access, supports_linux};
pub use nova_app_manifest::{FILE as MANIFEST, PROGRAM};

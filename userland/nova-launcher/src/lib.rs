//! Applicazioni sul disco e loro avvio.
//!
//! Un'applicazione è una cartella con [`MANIFEST`] e [`PROGRAM`]. Il manifesto dice che cosa vorrebbe
//! usare; che cosa può usare davvero lo decide il servizio dei permessi, e l'avvio consegna soltanto
//! quello.

#![forbid(unsafe_code)]

mod application;
#[cfg(target_os = "nova")]
mod launch;
mod manifest;

pub use application::{Application, MANIFEST, OpenError, PROGRAM};
#[cfg(target_os = "nova")]
pub use launch::{audio_access, command};
pub use manifest::{Manifest, ManifestError, Permission};

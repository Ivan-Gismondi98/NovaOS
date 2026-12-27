//! Creazione di applicazioni di NOVA OS: progetti, compilazione e pacchetti firmati.
//!
//! La usano il programma `nova-sdk`, dentro il kit, e `cargo nova`, che prepara il kit.

#![forbid(unsafe_code)]

pub mod kit;
pub mod package;
pub mod project;

/// Errore già pronto per essere mostrato a chi usa lo strumento.
pub type Error = Box<dyn std::error::Error>;

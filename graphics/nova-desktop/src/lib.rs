//! Desktop Shell: la barra superiore, il dock e i loro menu.
//!
//! È un programma della sessione, separato dal servizio grafico: se si interrompe le finestre restano e il gestore
//! delle applicazioni lo riavvia. [`State`] sa che cosa mostrare e che cosa fare quando l'utente usa un comando;
//! `run` lo collega ai servizi.

#![forbid(unsafe_code)]

mod installed;
mod layers;
#[cfg(target_os = "nova")]
mod program;
mod state;

pub use installed::{Installed, read_installed};
pub use layers::{BAR, DOCK, MENU, Part};
#[cfg(target_os = "nova")]
pub use program::{Options, run};
pub use state::{Command, Face, Menu, State};

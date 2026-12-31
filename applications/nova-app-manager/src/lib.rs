//! Gestore delle applicazioni di una sessione.
//!
//! È il programma della sessione: riceve i canali dell'utente e avvia la scrivania, a cui consegna solo
//! quelli che le servono. La scrivania chiede di avviare le applicazioni, e ognuna riceve da qui ciò che
//! l'utente le ha concesso.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod channels;
#[cfg(target_os = "nova")]
mod controls;
#[cfg(target_os = "nova")]
mod display;
#[cfg(target_os = "nova")]
mod file_chooser;
#[cfg(target_os = "nova")]
mod fonts;
#[cfg(target_os = "nova")]
mod manager;
#[cfg(target_os = "nova")]
mod password_chooser;
#[cfg(target_os = "nova")]
mod pressure;
#[cfg(target_os = "nova")]
mod relay;
#[cfg(target_os = "nova")]
mod zone;

#[cfg(target_os = "nova")]
pub use channels::Channels;
#[cfg(target_os = "nova")]
pub use manager::run;

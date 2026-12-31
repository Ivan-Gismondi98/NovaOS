//! Servizio dell'intelligenza artificiale locale.
//!
//! [`Assistant`] conserva le scelte dell'utente e passa le domande al programma che esegue il modello, che si avvia solo
//! quando serve e si chiude da sé quando non serve più. Quel programma riceve soltanto la domanda e ciò che l'utente
//! permette di leggere, e restituisce soltanto testo.

#![forbid(unsafe_code)]

mod access;
mod assistant;
mod choice;
#[cfg(target_os = "nova")]
mod client;
pub mod documents;
mod measures;
pub mod memories;
#[cfg(target_os = "nova")]
mod system;

pub use access::Permits;
pub use assistant::{Assistant, Engine, IDLE, News, Passage, System, Window};
pub use choice::Choice;
#[cfg(target_os = "nova")]
pub use client::{Hub, Intelligence, Started, start};
pub use measures::{Measures, describe};
#[cfg(target_os = "nova")]
pub use system::Computer;

//! Servizio dell'intelligenza artificiale locale.
//!
//! [`Assistant`] conserva le scelte dell'utente e passa le domande al programma che esegue il modello, che si avvia solo
//! quando serve e si chiude da sé quando non serve più. Quel programma riceve soltanto la domanda, e restituisce soltanto
//! testo.

#![forbid(unsafe_code)]

mod assistant;
mod choice;
#[cfg(target_os = "nova")]
mod client;
#[cfg(target_os = "nova")]
mod system;

pub use assistant::{Assistant, Engine, IDLE, News, System};
pub use choice::Choice;
#[cfg(target_os = "nova")]
pub use client::{Intelligence, start};
#[cfg(target_os = "nova")]
pub use system::Computer;

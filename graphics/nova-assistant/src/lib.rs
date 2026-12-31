//! NOVA Assistant: comandi e domande scritti in italiano.
//!
//! I comandi li riconoscono regole fisse, da ciò che scrive l'utente: aprono applicazioni e impostazioni e cercano tra i
//! documenti, anche senza un modello. Il resto è una domanda per il modello locale. Dalla sua risposta non parte mai nulla:
//! se nomina qualcosa che si può aprire, la finestra lo propone con un pulsante.

#![forbid(unsafe_code)]

mod assistant;
mod command;
#[cfg(target_os = "nova")]
mod system;
mod view;

pub use assistant::{Computer, MINIMUM, NovaAssistant, SIZE, TITLE};
pub use command::{Command, Known, Meaning, suggest, understand};
#[cfg(target_os = "nova")]
pub use system::{System, options};
pub use view::QUESTION;

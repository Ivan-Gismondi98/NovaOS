//! RustySecurity: che cosa protegge il computer, che cosa manca ancora, e il registro delle operazioni.
//!
//! La finestra legge soltanto. Il registro lo vede chi riscrive la password di un amministratore: il servizio delle
//! identità la controlla e consegna un canale da cui non si può scrivere.

#![forbid(unsafe_code)]

mod protections;
mod security;
#[cfg(target_os = "nova")]
mod system;
mod text;
mod view;

pub use nova_audit_log::Result as Outcome;
pub use protections::{Facts, Firewall};
pub use security::{Computer, Entry, MINIMUM, Refusal, SIZE, Security, TITLE, Viewer};
#[cfg(target_os = "nova")]
pub use system::{System, options};

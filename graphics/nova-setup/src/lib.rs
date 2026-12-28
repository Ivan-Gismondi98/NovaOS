//! Installazione e riparazione di NOVA OS, dal supporto da cui è partito il computer.
//!
//! [`Setup`] accompagna l'utente un passo alla volta: sceglie il disco, legge che cosa cambierà e conferma. **Nulla
//! viene scritto prima della conferma**, e se il piano cancella dei dati serve anche una spunta a parte. Il lavoro lo fa
//! [`Computer`], che riceve lo stesso piano mostrato all'utente.
//!
//! Con la stessa finestra si ripara un'installazione che non si avvia, vedere [`Fix`]. **Nessuna riparazione elimina
//! dei documenti:** di quelli danneggiati si vede soltanto l'elenco.

#![forbid(unsafe_code)]

mod repair;
mod setup;
#[cfg(target_os = "nova")]
mod system;
mod text;
mod view;

pub use nova_install_plan as plan;
pub use repair::{Documents, Existing, Fix, Trouble};
pub use setup::{BORDER, Computer, Drive, End, Failure, News, Setup};
#[cfg(target_os = "nova")]
pub use system::{Options, run};

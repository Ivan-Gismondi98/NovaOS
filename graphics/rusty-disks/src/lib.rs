//! RustyDisks: controlla un disco esterno, ne recupera i file e lo ripara.
//!
//! [`Repair`] accompagna l'utente un passo alla volta. Il lavoro lo fa il servizio `nova-disk-repair`, che si raggiunge
//! con [`Disks`]: questa finestra non vede mai il contenuto di un disco. Il servizio non può sapere se l'utente ha
//! confermato, quindi **un'eliminazione parte soltanto da qui**, una perdita alla volta e dopo averla mostrata.

#![forbid(unsafe_code)]

mod repair;
#[cfg(target_os = "nova")]
mod system;
mod text;
mod view;

pub use nova_disk_repair::protocol;
pub use repair::{Disks, MINIMUM, Repair, SIZE, TITLE, Volume};
#[cfg(target_os = "nova")]
pub use system::{System, options};

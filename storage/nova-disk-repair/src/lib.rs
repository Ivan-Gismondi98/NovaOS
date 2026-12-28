//! Riparazione di un disco esterno per conto di una finestra, che non lo raggiunge mai.
//!
//! [`Service`] prende un volume ext4, lo esamina con `nova-ext4-check` e ne copia altrove i file. Elimina una perdita alla
//! volta, solo dopo averla provata in memoria e averne ricevuto il biglietto: così ogni eliminazione è stata prima
//! descritta a chi la chiede. **Non può sapere se l'utente ha davvero confermato**: spetta alla finestra, che è l'unica ad
//! avere il canale.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
pub mod client;
#[cfg(target_os = "nova")]
pub mod disks;
mod folder;
pub mod protocol;
mod service;

pub use service::{BACKUPS, Places, Service};

//! RustyStore: applicazioni e aggiornamenti dagli archivi che l'utente ha scelto.
//!
//! [`Store`] è la finestra. Un archivio si riconosce dalla chiave, che l'utente scrive una volta: il resto, compreso
//! l'indirizzo, può essere alterato da altri. **Nessun archivio è già presente**, e nulla si installa senza la password di
//! un amministratore. I controlli che contano li ripete il servizio dei pacchetti.

#![forbid(unsafe_code)]

mod archive;
mod store;
#[cfg(target_os = "nova")]
mod system;
mod text;
mod view;

pub use archive::{Archive, read_archives, write_archives};
pub use store::{Failure, Installation, Job, MINIMUM, SIZE, Services, Store, TITLE};
#[cfg(target_os = "nova")]
pub use system::{System, options};

//! Finestra di sistema con cui l'utente sceglie un file per un'applicazione.
//!
//! L'applicazione riceve una copia del file e il suo nome, con [`Owner::send`]. Non sa in che cartella si trova né che
//! cosa c'è intorno, e non riceve nulla se l'utente rinuncia.

#![forbid(unsafe_code)]

mod chooser;
#[cfg(target_os = "nova")]
mod system;
mod view;

pub use chooser::{Chooser, Owner};
#[cfg(target_os = "nova")]
pub use system::options;
pub use view::{MINIMUM, SIZE, TITLE};

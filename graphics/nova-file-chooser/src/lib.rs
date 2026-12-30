//! Finestra di sistema con cui l'utente sceglie un file per un'applicazione, o dove salvarne uno.
//!
//! L'applicazione riceve una copia del file e il suo nome, con [`Owner::send`]. Non sa in che cartella si trova né che
//! cosa c'è intorno, e non riceve nulla se l'utente rinuncia. Di un file da salvare conosce
//! solo il nome che ha preso.

#![forbid(unsafe_code)]

mod chooser;
mod save;
#[cfg(target_os = "nova")]
mod system;
mod view;

pub use chooser::{Chooser, Owner};
#[cfg(target_os = "nova")]
pub use system::{Client, options};
pub use view::{FOLDER_TITLE, MINIMUM, SAVE_TITLE, SIZE, TITLE};

//! Finestra di sistema con cui l'utente consegna al browser una password conservata in `RustyVault`.
//!
//! Il browser dice l'origine della pagina, con [`Owner`], e non vede altro: né l'archivio, né se esiste, né quante voci
//! contiene. Qui si legge l'archivio, si chiede la password principale e si mostrano solo le voci di quella stessa
//! origine. Esce una sola voce, scelta con un clic.

#![forbid(unsafe_code)]

mod chooser;
#[cfg(target_os = "nova")]
mod system;
mod view;

pub use chooser::{Chooser, Owner, Services};
#[cfg(target_os = "nova")]
pub use system::{Archives, Client, options};
pub use view::{MINIMUM, SIZE, TITLE};

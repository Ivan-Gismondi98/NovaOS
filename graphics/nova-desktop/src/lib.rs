//! Desktop Shell: la barra superiore, il dock, il launcher e i loro menu.
//!
//! È un programma della sessione, separato dal servizio grafico: se si interrompe le finestre restano e il gestore
//! delle applicazioni lo riavvia. [`State`] sa che cosa mostrare e che cosa fare quando l'utente usa un comando;
//! `run` lo collega ai servizi.

#![forbid(unsafe_code)]

mod applications;
mod cards;
#[cfg(target_os = "nova")]
mod cards_link;
mod carry;
mod controls;
mod copies;
mod dock;
mod documents;
#[cfg(target_os = "nova")]
mod documents_link;
mod edit;
mod find;
mod installed;
mod launcher;
mod layers;
mod notifications;
mod overview;
mod peek;
mod permissions;
#[cfg(target_os = "nova")]
mod program;
mod search;
mod state;
mod titles;
mod updates;
#[cfg(target_os = "nova")]
mod updates_link;
mod vpn;
#[cfg(target_os = "nova")]
mod vpn_link;
mod wifi;
#[cfg(target_os = "nova")]
mod wifi_link;
mod zoom;

/// Perché un'applicazione con il motore delle pagine non si apre.
pub const NO_ENGINE_MEMORY: &str =
    "Per questa applicazione servono 700 MB di memoria liberi: chiudine altre e riprova.";

/// Perché il computer non si sospende.
pub const EXTERNAL_DISK: &str = "Prima di sospendere il computer espelli i dischi esterni.";

pub use carry::CARRIED;
pub use documents::{Document, Documents, Finder};
pub use edit::DockLook;
pub use installed::{Installed, Shelves, has_trash};
pub use layers::{BAR, DOCK, MENU, NOTE, Part};
pub use notifications::{BANNER, Entry, Source};
pub use peek::PEEK;
#[cfg(target_os = "nova")]
pub use program::{Options, run};
pub use search::search;
pub use state::{Command, End, Face, Menu, State};
pub use titles::Titles;
pub use vpn::{VpnChange, Vpns};
pub use wifi::{Wifi, WifiChange};

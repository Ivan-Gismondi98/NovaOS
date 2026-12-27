//! RustyFiles: i file di chi usa il computer.
//!
//! [`Files`] conserva ciò che si vede e reagisce alle azioni. [`Transfer`] e [`Trash`] fanno il lavoro sul disco, e
//! da loro dipende che nulla vada perso: valgono anche senza la finestra.

#![forbid(unsafe_code)]

mod disks;
mod files;
mod folder;
mod picture;
#[cfg(target_os = "nova")]
mod system;
#[cfg(test)]
mod tests;
mod text;
mod transfer;
mod trash;
mod view;

pub use disks::{Content, Disk, Disks, NoDisks};
pub use files::{Files, MINIMUM, Place, SIZE, TITLE};
pub use folder::Item;
#[cfg(target_os = "nova")]
pub use system::{System, options};
pub use text::date;
pub use transfer::{Done, Failure, Kind, Transfer, clean, free_name, is_partial};
pub use trash::{Trash, Trashed};

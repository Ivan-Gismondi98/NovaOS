//! RustyFiles: i file di chi usa il computer.
//!
//! [`Files`] conserva ciò che si vede e reagisce alle azioni. [`Transfer`], [`Pack`], [`Unpack`] e [`Trash`] fanno il lavoro sul disco, e
//! da loro dipende che nulla vada perso: valgono anche senza la finestra.

#![forbid(unsafe_code)]

mod archive;
mod disks;
mod files;
mod folder;
#[cfg(target_os = "nova")]
mod system;
#[cfg(test)]
mod tests;
mod text;
mod thumbnails;
mod tidy;
mod transfer;
mod trash;
mod view;
mod zip;

pub use archive::{Pack, Unpack};
pub use disks::{Content, Disk, Disks, NoDisks};
pub use files::{Files, MINIMUM, Place, SIZE, TITLE};
pub use folder::{Finder, Item, read as read_folder};
pub use nova_volumes::Label;
#[cfg(target_os = "nova")]
pub use system::{System, options};
pub use text::{about, check_name, count, date, name};
pub use tidy::{Plan, Tidied, last_record};
pub use transfer::{Done, Failure, Kind, Transfer, clean, free_name, is_partial};
pub use trash::{Trash, Trashed};
pub use zip::Fault;

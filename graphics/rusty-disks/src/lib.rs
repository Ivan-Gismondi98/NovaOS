//! RustyDisks: controlla un disco esterno, ne recupera i file, lo ripara e lo divide in volumi.
//!
//! [`Repair`] accompagna l'utente un passo alla volta. Il lavoro lo fa il servizio `nova-disk-repair`, che si raggiunge
//! con [`Disks`]: questa finestra non vede il contenuto di un disco, tranne i
//! nomi nella cartella principale di un volume che l'utente chiede di eliminare. Il servizio non può sapere se l'utente ha
//! confermato, quindi **un'eliminazione parte soltanto da qui**, una alla volta e dopo averla mostrata.

#![forbid(unsafe_code)]

mod repair;
mod split;
#[cfg(target_os = "nova")]
mod system;
mod text;
mod view;

pub use nova_disk_repair::protocol;
pub use nova_volumes::Label;
pub use nova_volumes::external::{Area, Disk, DiskState, Format};
pub use repair::{Disks, MINIMUM, Repair, SIZE, TITLE, Volume};
pub use split::{Contents, Drive};
#[cfg(target_os = "nova")]
pub use system::{System, options};

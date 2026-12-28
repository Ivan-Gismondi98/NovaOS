//! `RustyVault`: le password dell'utente, in un archivio cifrato sul suo computer.
//!
//! [`Vault`] è la finestra. L'archivio si apre con una password principale, diversa da quella del computer, oppure con
//! la chiave di recupero mostrata una volta sola. Una copia si salva, e si riprende, dove vuole l'utente. Dopo cinque minuti senza utilizzo si chiude da solo. Il programma non
//! ha la rete: nulla lascia il computer.
//!
//! Cifratura e formato sono in `nova-password-archive`, e **attendono la revisione di un esperto**.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod system;
mod text;
mod vault;
mod view;

#[cfg(target_os = "nova")]
pub use system::{System, options, random};
pub use vault::{Answer, MINIMUM, SIZE, Services, TITLE, Vault};

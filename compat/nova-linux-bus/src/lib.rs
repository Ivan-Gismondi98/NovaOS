//! Finestre per scegliere un file, chieste dai programmi per Linux al portale di `xdg-desktop-portal` con D-Bus.
//!
//! [`Server`] parla con un solo programma e non fa chiamate al sistema: chi lo usa gli consegna i byte ricevuti, ne ritira
//! quelli da inviare e gli presta un [`Chooser`] con cui aprire la finestra. Si prova quindi su Linux, anche con programmi
//! veri.
//!
//! Non è un bus: il programma è solo, e trova soltanto il portale. Chiunque altro cerchi risulta assente. Le richieste
//! possono essere ostili: una che non si capisce chiude la connessione.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod message;
mod portal;
mod server;
#[cfg(test)]
mod tests;
mod wire;

pub use server::{Chooser, Pending, Server};

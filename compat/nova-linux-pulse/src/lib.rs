//! Suono dei programmi per Linux: la parte del servizio nel protocollo di PulseAudio, che usano molti programmi con
//! finestre.
//!
//! [`Server`] parla con un solo programma e non fa chiamate al sistema: chi lo usa gli consegna i byte ricevuti, ne ritira
//! quelli da inviare e gli presta un [`Card`] con cui suonare e registrare. Si prova quindi su Linux, anche con programmi
//! veri.
//!
//! Il programma vede un altoparlante, un microfono e i propri flussi. Volumi e dispositivi del sistema restano
//! all'utente. Le richieste possono essere ostili: una che non si capisce chiude la connessione.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod format;
mod info;
mod server;
mod streams;
mod tags;
#[cfg(test)]
mod tests;

pub use server::Server;
pub use streams::{Card, Input, Output, Refusal};

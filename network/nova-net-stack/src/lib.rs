//! Protocolli TCP/IP su una scheda di rete, con la libreria `smoltcp`.
//!
//! Non dipende da NOVA OS: chi la usa fornisce la scheda ([`Link`]), l'ora e byte casuali. Nulla
//! avviene da solo: [`Stack::poll`] esegue il lavoro pronto e [`Stack::next_poll`] dice quando
//! servirà di nuovo.
//!
//! Gli indirizzi arrivano dalla rete: quello IPv4 con DHCP, quelli IPv6 dai router. Finché mancano nessuna
//! connessione è possibile, e quando cambiano quelle aperte si chiudono.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod link;
mod pace;
mod stack;
#[cfg(test)]
mod tests;
mod tunnel;

pub use link::Link;
pub use smoltcp::socket::tcp::State;
pub use stack::{Configuration, Connection, Listener, Port, Query, Refusal, Stack, max_message};
pub use tunnel::Tunnel;

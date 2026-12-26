//! Segreti degli utenti, per esempio le credenziali di un'applicazione.
//!
//! Ogni utente ha un [`Vault`], che si apre con una chiave ricavata dalla sua password. Sul disco c'è
//! solo il contenuto cifrato: senza la password non lo legge nemmeno chi possiede il computer.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod vault;

pub use vault::{Error, MAX_FILE, MAX_PER_SPACE, OpenError, Random, Space, Vault};

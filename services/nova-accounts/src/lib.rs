//! Utenti, gruppi e password: regole e formato sul disco, senza accesso ai file.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod accounts;
mod password;
mod throttle;

pub use accounts::{Account, Accounts, Error, Group, MAX_ACCOUNTS};
pub use password::{Password, PasswordError, SALT, UserKey};
pub use throttle::Throttle;

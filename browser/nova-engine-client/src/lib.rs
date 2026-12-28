//! Motore di NOVA Browser, visto dal browser.
//!
//! [`Link`] scambia i messaggi senza mai attendere il motore: due thread leggono e scrivono al suo posto. Un motore che
//! manda messaggi fuori dal protocollo, non risponde o si interrompe dà un [`Broken`], e il browser ne avvia un altro.
//! `Engine`, solo su NOVA OS, avvia il processo isolato e ne possiede la memoria delle immagini.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod engine;
mod link;

#[cfg(target_os = "nova")]
pub use engine::{Engine, LIMIT, Place};
pub use link::{Broken, Link};
pub use nova_engine_protocol::{Button, Command, Event, Header, Key, MAX_PART, PIXEL, Point, Size};

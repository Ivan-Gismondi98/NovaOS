//! Motore di NOVA Browser, visto dal browser.
//!
//! [`Link`] scambia i messaggi senza mai attendere il motore: due thread leggono e scrivono al suo posto. Un motore che
//! manda messaggi fuori dal protocollo, non risponde o si interrompe dà un [`Broken`], e il browser ne avvia un altro.
//! `Engine`, solo su NOVA OS, avvia il processo isolato e ne possiede la memoria delle immagini.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod engine;
mod link;
#[cfg(target_os = "linux")]
mod local;

#[cfg(target_os = "nova")]
pub use engine::{Engine, LIMIT, MEMORY, Place};
pub use link::{Broken, Link, Outside, Replies, no_network};
#[cfg(target_os = "linux")]
pub use local::Local;
pub use nova_engine_protocol::{
    Answer, Area, Button, Choice, Command, Cursor, Event, FIRST_TAB, Header, Key, MAX_CLIPBOARD,
    MAX_COOKIES, MAX_FOUND, MAX_HOST, MAX_PART, MAX_PROGRAMS, MAX_SIDE, MAX_SITES, MAX_TABS,
    MAX_TEXT, Modifiers, OWN_TABS, PIXEL, Point, Question, Reply, Request, SCALES, SOUND_FRAME,
    SOUND_RATE, Site, Size, Step, Traces, WINDOW, ZOOMS,
};

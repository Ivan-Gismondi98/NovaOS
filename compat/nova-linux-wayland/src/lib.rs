//! Finestre dei programmi per Linux: la parte del servizio grafico nel protocollo Wayland.
//!
//! [`Server`] parla con un solo programma e non fa chiamate al sistema: chi lo usa gli consegna i byte ricevuti e gli
//! eventi di NOVA OS, e ne ritira i byte da inviare e le [`Action`] da eseguire. Si prova quindi su Linux, anche con
//! programmi veri.
//!
//! Il contenuto di ogni finestra si compone qui, dalle parti che il programma disegna separatamente. Le richieste possono
//! essere ostili: una sbagliata chiude la connessione con un errore, come farebbe ogni altro sistema.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod clipboard;
mod drag;
mod input;
mod keymap;
mod objects;
mod pixels;
mod server;
mod surface;
#[cfg(test)]
mod tests;
mod wire;

pub use pixels::Rect;
pub use server::{Action, Reader, Server};

//! Gesti di sistema: riconoscimento, e messaggi tra chi conosce le dita e chi le interpreta.
//!
//! Il servizio grafico invia al NOVA Gesture Manager i movimenti delle dita con [`Request`] e riceve per ognuno
//! un [`Outcome`]. Il servizio non vede finestre, tasti o dispositivi: sa solo dove si trovano le dita. [`Recognizer`]
//! è la parte che riconosce, e si prova su Linux.
#![no_std]

extern crate alloc;

mod message;
mod recognizer;

#[cfg(test)]
mod tests;

pub use message::{
    Change, Frame, MAX_CHANGES, MAX_LENGTH, Outcome, PROTOCOL, REPLY, Request, SERVICE,
};
pub use recognizer::Recognizer;

//! Schede audio conformi alla specifica Intel High Definition Audio 1.0a.
//!
//! Una scheda è composta da un controller, che legge e scrive la memoria, e da uno o più codec, che
//! contengono convertitori, volumi e prese. [`Controller`] parla con il primo, [`Codec`] descrive un codec e
//! ne trova i percorsi, [`Playback`] e [`Capture`] seguono il suono in memoria. Il crate non attende e non
//! chiede memoria: entrambe le cose spettano al driver.

#![no_std]

mod codec;
mod controller;
mod stream;

pub use codec::{Ask, Codec, Outputs, Verb};
pub use controller::{Commands, Controller, Response, Stream};
pub use stream::{Capture, Playback, STREAM_LENGTH};

/// Classe e sottoclasse PCI delle schede di questo tipo.
pub const CLASS: [u8; 2] = [0x04, 0x03];
/// Regione PCI con i registri.
pub const REGION: u8 = 0;

#[cfg(test)]
mod tests;

//! Parti del servizio audio che non dipendono dal sistema: unione dei suoni e albero dei programmi.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod mix;
mod programs;

pub use mix::{Fade, Gain, Mix};
pub use programs::Programs;

//! Parti del servizio audio che non dipendono dal sistema: unione dei suoni e albero dei programmi.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod effects;
mod lowering;
mod mix;
mod programs;

pub use effects::Placement;
pub use lowering::Lowering;
pub use mix::{Fade, Gain, Master, Mix};
pub use programs::Programs;

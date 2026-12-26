//! Disegna sul processore le scene di `nova-ui-core`, in una memoria con i colori premoltiplicati.
//!
//! La usano il servizio grafico, senza libreria standard, e il prototipo su Linux.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(any(feature = "std", test))]
extern crate std;

mod area;
pub mod blur;
mod retained;
mod vello;

pub use area::{Area, Target};
pub use retained::{Background, Retained};
pub use vello::{Icons, NoIcons, Renderer, Timing, UI_WIDTH, VelloEngine, icon_place};

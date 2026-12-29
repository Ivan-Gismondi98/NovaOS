//! Assegnazione della memoria del kernel.
//!
//! Il crate decide soltanto quali pagine e quali indirizzi usare: non legge né scrive la memoria
//! che assegna, quindi non contiene codice `unsafe` e si prova su Linux. Le tabelle di pagina
//! stanno in `nova-hal`, perché dipendono dal processore.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod budget;
mod frames;
mod ranges;

pub use budget::{Budget, CROSSED};
pub use frames::{FrameAllocator, FreeError, bitmap_words};
pub use ranges::{MAX_FREE_RANGES, RangeAllocator, RangeError};

pub const PAGE_SIZE: u64 = 4096;

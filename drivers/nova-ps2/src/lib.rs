//! Tastiera e mouse PS/2, che nei portatili sono quasi sempre la tastiera e il touchpad interni.
//!
//! [`Controller`] parla con il controller 8042 attraverso [`Ports`]; [`Keyboard`] e [`Mouse`] traducono ciò che
//! arriva negli eventi di `nova-input`. Nessuno dei tre conosce il kernel, quindi si provano su Linux.

#![no_std]

mod controller;
mod keyboard;
mod mouse;
#[cfg(test)]
mod tests;

pub use controller::{Controller, Data, Failure, Port, Ports, Source};
pub use keyboard::Keyboard;
pub use mouse::{Model, Mouse};

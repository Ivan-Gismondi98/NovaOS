//! Regole del NOVA Interaction Engine (REV17).
//!
//! 1. [`PointerRecognizer`] e [`TouchRecognizer`] trasformano contatti e pulsanti in eventi;
//! 2. ogni evento corrisponde a una [`Interaction`];
//! 3. [`Engine::resolve`] cerca nel [`Profile`] l'[`Operation`] da eseguire.
//!
//! Il crate non legge dispositivi e non esegue operazioni. Il tempo arriva da fuori, in
//! millisecondi di un orologio che non torna indietro: le prove sono quindi ripetibili.
#![no_std]

extern crate alloc;

mod engine;
mod format;
mod interaction;
mod library;
mod operation;
mod pointer;
mod presets;
mod profile;
mod touch;

#[cfg(test)]
mod tests;

pub use engine::{Assistance, Engine, Resolution, Target};
pub use format::{FormatError, MAX_FILE_SIZE};
pub use interaction::{Button, Direction, Interaction, Key, Modifiers};
pub use library::{LibraryError, ProfileLibrary};
pub use operation::{Operation, Risk};
pub use pointer::{Hold, PointerEvent, PointerRecognizer};
pub use presets::Preset;
pub use profile::{
    Binding, Context, Difference, HOLD_STAGES, Problem, Profile, Scope, Thresholds, Warning,
};
pub use touch::{TouchEvent, TouchRecognizer};

/// Millisecondi di un orologio monotono.
pub type Millis = u64;

/// Posizione in pixel logici.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Position {
    pub x: f32,
    pub y: f32,
}

impl Position {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    fn minus(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }

    fn distance_squared(self, other: Self) -> f32 {
        let delta = self.minus(other);
        delta.x * delta.x + delta.y * delta.y
    }
}

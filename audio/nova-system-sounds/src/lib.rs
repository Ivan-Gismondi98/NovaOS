//! Regole dei suoni di sistema: catalogo, preferenze dell'utente, lettura dei file, limiti alla
//! riproduzione e messaggi del servizio. Non accede al sistema.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod attenuation;
mod catalog;
mod preferences;
pub mod protocol;
mod voices;
mod wave;

pub use attenuation::Attenuation;
pub use catalog::{Catalog, MAX_ID, MAX_PATH, MAX_SOUNDS, Sound, Tier};
pub use nova_audio_protocol::Volume;
pub use preferences::{MAX_LENGTH, Preferences, Preset, Profile};
pub use voices::{APPLICATION_PAUSE, BURST, BURST_WINDOW, Decision, REPEAT, VOICES, Voices};
pub use wave::{MAX_FILE, MAX_SECONDS, Wave};

/// Errori, divisi per ciò che si stava leggendo.
pub mod error {
    pub use crate::catalog::Error as Catalog;
    pub use crate::preferences::Error as Preferences;
    pub use crate::wave::Error as Wave;
}

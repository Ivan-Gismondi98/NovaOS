//! RustyShot: un'immagine di ciò che mostra lo schermo, da salvare o scartare.
//!
//! [`Picture`] prepara il file PNG e l'anteprima, una riga alla volta. [`Shot`] è la finestra.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod capture;
mod picture;
#[cfg(target_os = "nova")]
mod places;
mod region;
mod save;
mod window;

#[cfg(target_os = "nova")]
pub use capture::{capture, options};
pub use picture::Picture;
#[cfg(target_os = "nova")]
pub use places::System;
pub use region::Region;
pub use save::save;
pub use window::{
    CLOSE, CUT, MINIMUM, PICTURE, PREVIEW, Places, SAVE, SAVE_ELSEWHERE, SIZE, Shot, TITLE,
};

//! RustyPhotos: le immagini di una cartella, una alla volta.
//!
//! [`Photos`] è la finestra. [`crop`] prepara la parte visibile di un'immagine.

#![forbid(unsafe_code)]

mod crop;
#[cfg(target_os = "nova")]
mod system;
mod window;

#[cfg(target_os = "nova")]
pub use system::options;
pub use window::{
    BACK, FIT, LARGER, MINIMUM, NEXT, PICTURE, Photos, SIZE, SMALLER, TITLE, TURN, names,
};

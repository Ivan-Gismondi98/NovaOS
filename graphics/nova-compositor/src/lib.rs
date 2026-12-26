//! Compone uno schermo: sfondo, cornici disegnate dal sistema e contenuto delle finestre.
//!
//! Non accede al sistema: legge le immagini dei programmi tramite [`Contents`] e scrive lo schermo
//! tramite [`Output`]. A ogni [`Canvas::update`] ridisegna solo le zone cambiate, una riga alla volta e
//! dalla finestra più vicina alla più lontana: ciò che è coperto non si legge.
//!
//! Di un programma conta solo il colore dei pixel. Forma, titolo e pulsanti sono del sistema, e una
//! finestra è sempre opaca: sotto ai pixel trasparenti si vede il colore di fondo del tema.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod arrange;
mod blend;
mod canvas;
mod frame;
mod spans;
mod wallpaper;
mod zone;

pub use arrange::arrange;
pub use canvas::{Canvas, Contents, Output};
pub use frame::style;
pub use wallpaper::Wallpaper;
pub use zone::{Damage, MAX_ZONES, Zone};

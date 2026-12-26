//! Compone uno schermo: sfondo, cornici disegnate dal sistema e contenuto delle finestre.
//!
//! Non accede al sistema: legge le immagini dei programmi tramite [`Contents`] e scrive lo schermo
//! tramite [`Output`]. A ogni [`Canvas::update`] ridisegna solo le zone cambiate, una riga alla volta e
//! dalla finestra più vicina alla più lontana: ciò che è coperto non si legge.
//!
//! [`Canvas::capture`] legge lo schermo per un programma che ne ha il permesso, e [`Canvas::set_notice`] lo
//! fa sapere all'utente.
//!
//! Il puntatore del mouse fa parte dell'immagine solo sugli schermi che non lo mostrano da soli, vedere
//! [`Canvas::set_cursor`].
//!
//! Di un programma conta solo il colore dei pixel. Forma, titolo e pulsanti sono del sistema, e una
//! finestra è sempre opaca: sotto ai pixel trasparenti si vede il colore di fondo del tema.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod arrange;
mod blend;
mod canvas;
mod cursor;
mod frame;
mod notice;
mod spans;
mod strip;
mod wallpaper;
mod zone;

pub use arrange::arrange;
pub use canvas::{Canvas, Contents, Output};
pub use cursor::{CURSOR_SIDE, CursorImage, draw_cursor};
pub use frame::style;
pub use wallpaper::Wallpaper;
pub use zone::{Damage, MAX_ZONES, Zone};

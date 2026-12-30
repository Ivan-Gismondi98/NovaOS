//! Audio e video delle pagine, senza sapere nulla di Servo né del browser.
//!
//! [`Feed`] riceve il file a pezzi, come arriva dalla rete. Un thread lo legge e lo decodifica ([`reader`]), un altro mostra le
//! immagini e consegna il suono al momento giusto ([`player`]). L'orologio è il suono che è uscito davvero.

mod audio;
mod feed;
mod formats;
mod picture;
mod player;
mod reader;

pub use feed::{Feed, Fetch, Full};
pub use formats::{Support, support};
pub use picture::Picture;
pub use player::{Info, News, Player, Screen, Speaker};

/// Campioni al secondo del suono consegnato, sempre stereo.
pub const RATE: u32 = 48_000;
/// Un istante di suono: sinistra e destra.
pub type Frame = [f32; 2];

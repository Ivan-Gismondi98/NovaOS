//! Voce italiana naturale del lettore dello schermo, con Pocket TTS e la voce «Giovanni».
//!
//! Il programma riceve frasi e risponde con i campioni: vedere `nova-voice-protocol`. Lo avvia `nova-voice`, che dice le
//! frasi con eSpeak NG quando questo non c'è o non è abbastanza veloce.

mod numbers;
mod text;
mod voice;

/// Campione nel formato di `nova-voice-protocol`.
pub fn integer(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
}

pub use voice::{MODEL, TOKENIZER, Voice};

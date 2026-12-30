//! Esegue un modello linguistico della famiglia Qwen3.
//!
//! [`Model`] legge i pesi, [`Words`] trasforma il testo in numeri e viceversa, e [`answer`] risponde a una domanda.

mod answer;
mod model;
mod words;

pub use answer::{MAX_ANSWER, answer};
pub use model::{Conversation, MAX_CONTEXT, Model};
pub use words::Words;

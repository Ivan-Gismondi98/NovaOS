//! Una risposta, una parola alla volta.

use std::error::Error;
use std::ops::ControlFlow;

use nova_intelligence_protocol::engine::Ending;

use crate::{MAX_CONTEXT, Model, Words};

/// Parole, o parti di parole, di una risposta.
pub const MAX_ANSWER: usize = 512;
/// Le ultime parole scritte, meno adatte a tornare subito.
const RECENT: usize = 64;
/// Quanto lo sono di meno.
const REPEATED: f32 = 1.1;

/// Risponde a `question`, con le informazioni in `context`, e consegna a `write` ogni pezzo appena è pronto. `write` riceve un testo vuoto quando la parola
/// non è ancora intera, e può interrompere.
pub fn answer(
    model: &Model,
    words: &Words,
    question: &str,
    context: &str,
    mut write: impl FnMut(&str) -> ControlFlow<()>,
) -> Result<Ending, Box<dyn Error>> {
    let mut next = words.question(question, context, MAX_CONTEXT - MAX_ANSWER)?;
    let mut conversation = model.begin(next.len() + MAX_ANSWER);
    let mut text = words.tokenizer.decode_stream(true);
    let mut written = Vec::new();
    while written.len() < MAX_ANSWER && next.len() <= conversation.left() {
        let mut scores = conversation.read(&next)?;
        let recent = &written[written.len().saturating_sub(RECENT)..];
        let word = choose(&mut scores, recent).ok_or("il modello non propone parole")?;
        if word == words.end {
            return Ok(Ending::Complete);
        }
        let part = text.step(word).map_err(|error| error.to_string())?;
        if write(&part.unwrap_or_default()).is_break() {
            return Ok(Ending::Stopped);
        }
        written.push(word);
        next = vec![word];
    }
    Ok(Ending::Cut)
}

/// La parola più adatta, sempre la stessa per la stessa conversazione.
fn choose(scores: &mut [f32], recent: &[u32]) -> Option<u32> {
    let mut recent = recent.to_vec();
    recent.sort_unstable();
    recent.dedup();
    for word in recent {
        let score = scores.get_mut(word as usize)?;
        *score = if *score > 0.0 {
            *score / REPEATED
        } else {
            *score * REPEATED
        };
    }
    let known = scores
        .iter()
        .enumerate()
        .filter(|(_, score)| !score.is_nan());
    let (word, _) = known.max_by(|(_, one), (_, other)| one.total_cmp(other))?;
    Some(word as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_just_written_needs_to_be_much_better() {
        assert_eq!(choose(&mut [1.0, 5.0, 4.9], &[]), Some(1));
        assert_eq!(choose(&mut [1.0, 5.0, 4.9], &[1, 1]), Some(2));
        assert_eq!(choose(&mut [1.0, 9.0, 4.9], &[1]), Some(1));
        assert_eq!(choose(&mut [-1.0, -1.05], &[0]), Some(1));
        assert_eq!(choose(&mut [f32::NAN, -1.0], &[]), Some(1));
        assert_eq!(choose(&mut [f32::NAN], &[]), None);
        assert_eq!(choose(&mut [1.0], &[7]), None);
    }
}

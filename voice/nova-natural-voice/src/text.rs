//! Prepara il testo come durante l'addestramento della voce: una frase per volta, con la maiuscola e il punto finale.
//!
//! Segue `text_chunking.py` e `italian.yaml` di Pocket TTS.

use ptts::preprocess::{Lang, Normalize};

use crate::numbers;

/// Token in una sola parte. Con parti più lunghe la voce può saltare delle parole.
const MAX_TOKENS: usize = 50;

/// Divide un testo nelle parti da dire una dopo l'altra. `tokens` conta quanti ne occupa un testo.
pub(crate) fn parts(text: &str, tokens: impl Fn(&str) -> usize) -> Vec<String> {
    // Nomi dei file, indirizzi e simboli, scritti come si leggono.
    let text = cleaned(text);
    let text = Normalize::for_lang(Lang::It).apply(&text);
    let mut parts: Vec<String> = Vec::new();
    for sentence in split(&numbers::spelled(&text), |last| ".!?…".contains(last)) {
        if tokens(&sentence) <= MAX_TOKENS {
            add(&mut parts, &sentence, &tokens);
            continue;
        }
        for clause in split(&sentence, |last| ",;:".contains(last)) {
            if tokens(&clause) <= MAX_TOKENS {
                add(&mut parts, &clause, &tokens);
                continue;
            }
            // Un elenco di parole senza punteggiatura.
            for word in clause.split(' ') {
                add(&mut parts, word, &tokens);
            }
        }
    }
    parts.iter().filter_map(|part| finished(part)).collect()
}

/// Unisce all'ultima parte ciò che ci sta.
fn add(parts: &mut Vec<String>, text: &str, tokens: impl Fn(&str) -> usize) {
    if let Some(last) = parts.last_mut() {
        let joined = format!("{last} {text}");
        if tokens(&joined) <= MAX_TOKENS {
            *last = joined;
            return;
        }
    }
    parts.push(text.to_owned());
}

/// Divide dopo le parole il cui ultimo carattere è uno di quelli indicati. Un punto dentro una parola non conta, come in
/// «relazione.txt».
fn split(text: &str, is_end: impl Fn(char) -> bool) -> Vec<String> {
    let mut pieces = vec![Vec::new()];
    for word in text.split(' ') {
        if let Some(last) = pieces.last_mut() {
            last.push(word);
        }
        if word.ends_with(&is_end) {
            pieces.push(Vec::new());
        }
    }
    pieces.retain(|piece| !piece.is_empty());
    pieces.iter().map(|piece| piece.join(" ")).collect()
}

/// Toglie o sostituisce i segni che la voce non conosce, e gli spazi superflui.
fn cleaned(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '"' | '“' | '”' | '„' | '«' | '»' | '(' | ')' | '[' | ']' => {}
            '’' | '‘' => result.push('\''),
            '–' | '—' => result.push(','),
            _ if character.is_control() => result.push(' '),
            _ => result.push(character),
        }
    }
    let words: Vec<_> = result.split_whitespace().collect();
    words.join(" ").replace(" ,", ",")
}

/// `None` se non c'è nulla da dire.
fn finished(text: &str) -> Option<String> {
    if !text.contains(char::is_alphanumeric) {
        return None;
    }
    let mut text = text.trim_end_matches([',', ';', ':', '-', ' ']).to_owned();
    if !text.ends_with(['.', '!', '?', '…']) {
        text.push('.');
    }
    let mut characters = text.chars();
    let first = characters.next()?;
    Some(first.to_uppercase().chain(characters).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Come se ogni parola fosse un token.
    fn words(text: &str) -> usize {
        text.split(' ').count()
    }

    #[test]
    fn short_phrases_become_sentences() {
        assert_eq!(parts("salva, pulsante", words), ["Salva, pulsante."]);
        assert_eq!(parts("Vuoi uscire?", words), ["Vuoi uscire?"]);
        assert_eq!(
            parts("  «Rete» – non   disponibile:\n", words),
            ["Rete, non disponibile."]
        );
        assert_eq!(parts("è spento", words), ["È spento."]);
        assert_eq!(
            parts("nota.txt, 2 di 12", words),
            ["Nota punto ti ics ti, due di dodici."]
        );
        for empty in ["", " \n ", "«»", "...", ", ;"] {
            assert!(parts(empty, words).is_empty(), "{empty:?}");
        }
    }

    #[test]
    fn long_texts_are_divided_between_sentences() {
        let sentence = "uno due tre quattro cinque sei sette otto nove dieci relazione.txt dodici.";
        let text = [sentence; 10].join(" ");
        let parts = parts(&text, words);
        assert_eq!(parts.len(), 4);
        assert!(parts.iter().all(|part| part.ends_with("dodici.")));
        assert!(parts.iter().all(|part| words(part) <= MAX_TOKENS));
    }

    #[test]
    fn nothing_is_lost_without_punctuation() {
        let commas = ["uno due tre quattro cinque sei sette,"; 20].join(" ");
        let plain = ["parola"; 120].join(" ");
        for text in [commas, plain] {
            let parts = parts(&text, words);
            assert!(parts.iter().all(|part| words(part) <= MAX_TOKENS));
            let total: usize = parts.iter().map(|part| words(part)).sum();
            assert_eq!(total, words(&text));
        }
    }
}

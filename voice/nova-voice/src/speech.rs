//! Dal testo ai campioni.

use std::borrow::Cow;
use std::path::Path;

use espeak_ng::{Error, EspeakNg};

const LANGUAGE: &str = "it";

pub struct Speech(EspeakNg);

impl Speech {
    /// Prepara la voce. `data` contiene ciò che copia `examples/dati.rs`. Dice subito una parola, per accorgersi se manca qualcosa.
    pub fn open(data: &Path) -> Result<Self, Error> {
        let speech = Self(EspeakNg::with_data_dir(LANGUAGE, data)?);
        speech.say("pronto")?;
        Ok(speech)
    }

    /// Campioni di un solo canale, [`crate::sound::SOURCE_RATE`] al secondo.
    pub fn say(&self, text: &str) -> Result<Vec<i16>, Error> {
        let (samples, _) = self.0.synth(&spelled(&plain(text)))?;
        Ok(samples)
    }
}

/// Vero per un solo carattere, scritto o cancellato, che si dice con il suo nome.
pub fn is_character(text: &str) -> bool {
    let word = text.strip_suffix(" cancellato").unwrap_or(text);
    let mut characters = word.chars();
    characters.next().is_some() && characters.next().is_none()
}

/// Toglie ciò che eSpeak NG interpreterebbe come un comando: i caratteri di controllo e i fonemi tra doppie parentesi
/// quadre. Il nome di un file può contenerli.
fn plain(text: &str) -> Cow<'_, str> {
    if !text.contains("[[") && !text.contains(char::is_control) {
        return text.into();
    }
    let text = text.replace(char::is_control, " ");
    text.replace('[', " [ ").into()
}

/// Un solo carattere, scritto o cancellato, si dice con il suo nome: eSpeak NG tacerebbe la punteggiatura e non
/// distinguerebbe le maiuscole e gli accenti.
fn spelled(text: &str) -> Cow<'_, str> {
    let (word, rest) = text.split_once(' ').unwrap_or((text, ""));
    // Con altro testo potrebbe essere l'inizio di una frase.
    if !matches!(rest, "" | "cancellato") {
        return text.into();
    }
    let mut characters = word.chars();
    let (Some(character), None) = (characters.next(), characters.next()) else {
        return text.into();
    };
    let name = match NAMES.iter().find(|(symbol, _)| *symbol == character) {
        Some((_, name)) => (*name).to_owned(),
        None if character.is_uppercase() => format!("{character} maiuscola"),
        None => return text.into(),
    };
    format!("{name} {rest}").into()
}

const NAMES: [(char, &str); 52] = [
    ('.', "punto"),
    (',', "virgola"),
    (';', "punto e virgola"),
    (':', "due punti"),
    ('…', "puntini di sospensione"),
    ('?', "punto interrogativo"),
    ('!', "punto esclamativo"),
    ('-', "trattino"),
    ('–', "lineetta"),
    ('—', "lineetta lunga"),
    ('_', "trattino basso"),
    ('\'', "apostrofo"),
    ('’', "apostrofo"),
    ('‘', "virgoletta semplice aperta"),
    ('"', "virgolette"),
    ('“', "virgolette aperte"),
    ('”', "virgolette chiuse"),
    ('«', "virgolette aperte"),
    ('»', "virgolette chiuse"),
    ('(', "parentesi aperta"),
    (')', "parentesi chiusa"),
    ('[', "quadra aperta"),
    (']', "quadra chiusa"),
    ('{', "graffa aperta"),
    ('}', "graffa chiusa"),
    ('<', "minore"),
    ('>', "maggiore"),
    ('=', "uguale"),
    ('+', "più"),
    ('*', "asterisco"),
    ('/', "barra"),
    ('\\', "barra inversa"),
    ('|', "barra verticale"),
    ('&', "e commerciale"),
    ('@', "chiocciola"),
    ('#', "cancelletto"),
    ('$', "dollaro"),
    ('€', "euro"),
    ('£', "sterlina"),
    ('%', "per cento"),
    ('°', "grado"),
    ('§', "paragrafo"),
    ('^', "accento circonflesso"),
    ('~', "tilde"),
    ('`', "accento grave"),
    ('•', "punto elenco"),
    ('à', "a accentata"),
    ('è', "e con accento grave"),
    ('é', "e con accento acuto"),
    ('ì', "i accentata"),
    ('ò', "o accentata"),
    ('ù', "u accentata"),
];

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn italian_is_spoken() {
        let data = std::env::temp_dir().join(format!("nova-voice-{}", std::process::id()));
        espeak_ng::install_bundled_languages(&data, &[LANGUAGE]).unwrap();
        let speech = Speech::open(&data).unwrap();
        let sounds = speech.0.text_to_phonemes("Perché gli gnocchi?").unwrap();
        assert_eq!(sounds, "perkˌe ʎɪ ɲˈokːɪ");
        let short = speech.say("Spegni").unwrap();
        let long = speech.say("Spegni, pulsante").unwrap();
        assert!(short.len() > crate::sound::SOURCE_RATE / 4);
        assert!(long.len() > short.len());
        assert!(long.iter().any(|sample| sample.abs() > 5000));
        // Un comando nel testo non cambia la voce.
        assert_eq!(
            speech.say("a\u{1}99Pb").unwrap(),
            speech.say("a 99Pb").unwrap()
        );
        assert!(
            !speech
                .say("")
                .unwrap()
                .iter()
                .any(|sample| sample.abs() > 5000)
        );
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn single_characters_have_a_name() {
        assert_eq!(spelled("?").trim(), "punto interrogativo");
        assert_eq!(spelled(". cancellato"), "punto cancellato");
        assert_eq!(spelled("B cancellato"), "B maiuscola cancellato");
        for text in [
            "b",
            "a casa",
            "A casa",
            "è tardi",
            "?!",
            "",
            "7",
            "spazio cancellato",
        ] {
            assert_eq!(spelled(text), text);
        }
    }

    #[test]
    fn characters_are_recognized() {
        for text in ["a", "B", "?", "é", "7 cancellato", ". cancellato"] {
            assert!(is_character(text), "{text}");
        }
        for text in ["", "ab", "a casa", "spazio cancellato", " cancellato"] {
            assert!(!is_character(text), "{text}");
        }
    }

    #[test]
    fn commands_are_removed() {
        assert_eq!(plain("Impostazioni, [1]"), "Impostazioni, [1]");
        assert_eq!(plain("a\u{1}50Pb\nc"), "a 50Pb c");
        assert!(!plain("[[[a]]").contains("[["));
    }
}

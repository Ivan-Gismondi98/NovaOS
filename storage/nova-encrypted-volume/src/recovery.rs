//! I due segreti che aprono i dati: la frase scelta da chi usa il computer, e la chiave di recupero, una seconda frase,
//! casuale, da conservare su carta.

use alloc::string::String;

use nova_vfs::DiskError;
use zeroize::Zeroizing;

/// Mancano I, L, O e U, che si confondono con altri caratteri o ne formano di sgraditi.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Cinque bit ciascuno: 140 in tutto.
const CHARACTERS: usize = 28;
const GROUP: usize = 4;
const MIN_LETTERS: usize = 12;
/// Una frase di una sola lettera ripetuta è lunga, ma si indovina subito.
const MIN_DIFFERENT: usize = 5;

/// Perché una frase nuova non va bene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeakPhrase {
    Short,
    Repetitive,
    /// È scritta come una chiave di recupero: non si distinguerebbero più.
    LooksLikeKey,
}

impl WeakPhrase {
    /// Che cosa correggere, da mostrare a chi la scrive.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::Short => "Servono almeno 12 caratteri",
            Self::Repetitive => "Usa caratteri più vari",
            Self::LooksLikeKey => "Scrivi una frase, non una chiave di recupero",
        }
    }
}

/// Controlla una frase nuova, prima di usarla.
pub fn check_phrase(phrase: &str) -> Result<(), WeakPhrase> {
    if phrase.chars().count() < MIN_LETTERS {
        return Err(WeakPhrase::Short);
    }
    let is_new = |(at, letter): &(usize, char)| !phrase[..*at].contains(*letter);
    if phrase.char_indices().filter(is_new).count() < MIN_DIFFERENT {
        return Err(WeakPhrase::Repetitive);
    }
    if is_recovery_key(phrase) {
        return Err(WeakPhrase::LooksLikeKey);
    }
    Ok(())
}

/// Vero se il testo è una chiave di recupero nella forma in cui si conserva.
#[must_use]
pub fn is_recovery_key(text: &str) -> bool {
    read_recovery_key(text).is_some_and(|key| *key == text)
}

/// Crea una chiave di recupero, come va mostrata e conservata: sette gruppi di quattro caratteri uniti da trattini.
pub fn new_recovery_key(
    mut random: impl FnMut(&mut [u8]) -> Result<(), DiskError>,
) -> Result<Zeroizing<String>, DiskError> {
    let mut bytes = Zeroizing::new([0; CHARACTERS]);
    random(&mut *bytes)?;
    Ok(group(
        bytes.iter().map(|byte| ALPHABET[usize::from(byte % 32)]),
    ))
}

/// Riporta alla forma originale una chiave di recupero scritta in minuscolo, senza trattini o con caratteri simili a quelli
/// giusti. `None` se il testo non può esserlo.
#[must_use]
pub fn read_recovery_key(text: &str) -> Option<Zeroizing<String>> {
    let mut found = Zeroizing::new([0; CHARACTERS]);
    let mut count = 0;
    for letter in text.bytes().filter(|byte| !matches!(byte, b' ' | b'-')) {
        let letter = match letter.to_ascii_uppercase() {
            b'O' => b'0',
            b'I' | b'L' => b'1',
            letter => letter,
        };
        if !ALPHABET.contains(&letter) {
            return None;
        }
        *found.get_mut(count)? = letter;
        count += 1;
    }
    (count == CHARACTERS).then(|| group(found.iter().copied()))
}

fn group(letters: impl Iterator<Item = u8>) -> Zeroizing<String> {
    // Con lo spazio già pronto il testo non si sposta, e non ne restano copie.
    let mut text = Zeroizing::new(String::with_capacity(CHARACTERS + CHARACTERS / GROUP));
    for (index, letter) in letters.enumerate() {
        if index > 0 && index % GROUP == 0 {
            text.push('-');
        }
        text.push(char::from(letter));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_read_however_it_is_written() {
        let mut next = 0;
        let key = new_recovery_key(|data| {
            for byte in data {
                *byte = next;
                next += 1;
            }
            Ok(())
        });
        let key = key.unwrap();
        assert_eq!(*key, "0123-4567-89AB-CDEF-GHJK-MNPQ-RSTV");
        for text in [
            "0123-4567-89AB-CDEF-GHJK-MNPQ-RSTV",
            "o i23 4567 89ab cdef ghjk mnpq rstv",
            "0L23456789ABCDEFGHJKMNPQRSTV",
        ] {
            assert_eq!(read_recovery_key(text), Some(key.clone()));
        }
        for text in [
            "",
            "0123",
            "una frase di ventotto letter",
            "0123-4567-89AB-CDEF-GHJK-MNPQ-RSTVW",
        ] {
            assert_eq!(read_recovery_key(text), None);
        }
    }

    #[test]
    fn a_weak_phrase_is_refused() {
        for (phrase, result) in [
            ("undici lett", Err(WeakPhrase::Short)),
            ("aaaa bbbb aaaa", Err(WeakPhrase::Repetitive)),
            (
                "0123-4567-89AB-CDEF-GHJK-MNPQ-RSTV",
                Err(WeakPhrase::LooksLikeKey),
            ),
            // Ventotto caratteri che una chiave potrebbe avere, ma scritti come una frase.
            ("nel mezzo del cammin di nostra eta", Ok(())),
            ("però così è più lunga", Ok(())),
        ] {
            assert_eq!(check_phrase(phrase), result, "{phrase}");
        }
    }

    #[test]
    fn without_random_numbers_there_is_no_key() {
        assert!(new_recovery_key(|_| Err(DiskError)).is_err());
    }
}

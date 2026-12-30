//! Chiave di recupero: una seconda frase, casuale, da conservare su carta.

use alloc::string::String;

use nova_vfs::DiskError;
use zeroize::Zeroizing;

/// Mancano I, L, O e U, che si confondono con altri caratteri o ne formano di sgraditi.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Cinque bit ciascuno: 140 in tutto.
const CHARACTERS: usize = 28;
const GROUP: usize = 4;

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
    fn without_random_numbers_there_is_no_key() {
        assert!(new_recovery_key(|_| Err(DiskError)).is_err());
    }
}

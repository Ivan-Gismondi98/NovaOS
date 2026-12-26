//! Creazione di password casuali.

use alloc::string::String;

use zeroize::Zeroizing;

pub const MIN_LENGTH: usize = 12;
pub const MAX_LENGTH: usize = 128;

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
/// Accettati da quasi tutti i siti, e senza significato in un indirizzo o in una riga di comando.
const SYMBOLS: &str = "!#%+-.:=?@_";
/// Facili da confondere quando si copiano a mano.
const SIMILAR: &str = "0O1lI";

/// Che cosa contiene una password. Le lettere minuscole ci sono sempre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub length: usize,
    pub upper: bool,
    pub digits: bool,
    pub symbols: bool,
    /// Senza caratteri che si somigliano.
    pub readable: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            length: 20,
            upper: true,
            digits: true,
            symbols: true,
            readable: false,
        }
    }
}

/// Crea una password con almeno un carattere di ogni tipo richiesto. `random` riempie i byte con numeri casuali
/// del sistema. `None` se non ci riesce o se la lunghezza non è ammessa.
pub fn generate(
    rules: &Rules,
    mut random: impl FnMut(&mut [u8]) -> bool,
) -> Option<Zeroizing<String>> {
    if !(MIN_LENGTH..=MAX_LENGTH).contains(&rules.length) {
        return None;
    }
    let kinds = [
        Some(LOWER),
        rules.upper.then_some(UPPER),
        rules.digits.then_some(DIGITS),
        rules.symbols.then_some(SYMBOLS),
    ];
    let is_wanted = |character: &char| !rules.readable || !SIMILAR.contains(*character);
    let mut alphabet = [0; 128];
    let mut count = 0;
    for character in kinds.iter().flatten().flat_map(|kind| kind.chars()) {
        if is_wanted(&character) {
            alphabet[count] = character as u8;
            count += 1;
        }
    }
    // I byte oltre l'ultimo multiplo si scartano: altrimenti alcuni caratteri sarebbero più probabili.
    let limit = 256 / count * count;
    // Se manca un tipo si ricomincia da capo, così ogni password ammessa resta ugualmente probabile. Con 12
    // caratteri succede circa 3 volte su 10: 1000 tentativi falliti non sono un caso.
    for _ in 0..1000 {
        let mut password = Zeroizing::new(String::with_capacity(rules.length));
        while password.len() < rules.length {
            let mut bytes = Zeroizing::new([0; 64]);
            if !random(&mut bytes[..]) {
                return None;
            }
            let missing = rules.length - password.len();
            let usable = bytes.iter().map(|byte| usize::from(*byte));
            let usable = usable.filter(|byte| *byte < limit).take(missing);
            password.extend(usable.map(|byte| char::from(alphabet[byte % count])));
        }
        let has = |kind: &&str| password.contains(|character| kind.contains(character));
        if kinds.iter().flatten().all(has) {
            return Some(password);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numeri ripetibili, con ogni byte ugualmente probabile.
    fn numbers(mut state: u64) -> impl FnMut(&mut [u8]) -> bool {
        move |bytes| {
            for byte in bytes {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                *byte = (state >> 24) as u8;
            }
            true
        }
    }

    #[test]
    fn every_requested_kind_is_present() {
        let mut random = numbers(1);
        let is_symbol = |character| SYMBOLS.contains(character);
        for length in [MIN_LENGTH, 20, MAX_LENGTH] {
            let rules = Rules {
                length,
                ..Rules::default()
            };
            for _ in 0..200 {
                let password = generate(&rules, &mut random).unwrap();
                assert_eq!(password.len(), length);
                assert!(password.contains(|c: char| c.is_ascii_lowercase()));
                assert!(password.contains(|c: char| c.is_ascii_uppercase()));
                assert!(password.contains(|c: char| c.is_ascii_digit()));
                assert!(password.contains(is_symbol));
            }
        }
        let simple = Rules {
            length: 30,
            upper: false,
            digits: true,
            symbols: false,
            readable: true,
        };
        for _ in 0..200 {
            let password = generate(&simple, &mut random).unwrap();
            assert!(password.chars().all(|c| {
                (c.is_ascii_lowercase() || c.is_ascii_digit()) && !SIMILAR.contains(c)
            }));
        }
    }

    #[test]
    fn characters_are_equally_likely() {
        let rules = Rules {
            length: 100,
            symbols: false,
            ..Rules::default()
        };
        let mut random = numbers(7);
        let mut counts = [0_u32; 128];
        for _ in 0..2000 {
            for byte in generate(&rules, &mut random).unwrap().bytes() {
                counts[usize::from(byte)] += 1;
            }
        }
        let used = counts.iter().filter(|count| **count > 0);
        assert_eq!(used.clone().count(), 62);
        // La media è 3226: con byte non scartati i primi 8 caratteri supererebbero 3900.
        assert!(used.clone().all(|count| (2900..3550).contains(count)));
    }

    #[test]
    fn failures_are_reported() {
        let wrong = |length| Rules {
            length,
            ..Rules::default()
        };
        assert!(generate(&wrong(MIN_LENGTH - 1), numbers(1)).is_none());
        assert!(generate(&wrong(MAX_LENGTH + 1), numbers(1)).is_none());
        assert!(generate(&Rules::default(), |_| false).is_none());
        // Un generatore bloccato non deve produrre una password.
        let stuck = |bytes: &mut [u8]| {
            bytes.fill(3);
            true
        };
        assert!(generate(&Rules::default(), stuck).is_none());
    }
}

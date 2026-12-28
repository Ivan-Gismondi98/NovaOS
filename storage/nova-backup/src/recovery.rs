//! Chiave di recupero, da scrivere su carta.

use std::fmt;
use std::io;

use zeroize::Zeroizing;

use crate::Random;
use crate::crypto::{self, Key};

/// 160 bit casuali: nessuno può trovarli per tentativi.
const SECRET: usize = 20;
/// Riconosce gli errori di copiatura.
const CHECK: usize = 2;
/// Cifre e lettere che non si confondono tra loro.
const DIGITS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const GROUP: usize = 4;

/// Apre le copie anche se il computer è perduto. Si mostra una volta sola e nessun file la contiene:
/// chi la perde, insieme al computer, perde le copie.
pub struct RecoveryKey(Zeroizing<[u8; SECRET]>);

impl RecoveryKey {
    pub fn generate(random: Random<'_>) -> io::Result<Self> {
        let mut secret = Zeroizing::new([0; SECRET]);
        random(&mut *secret)?;
        Ok(Self(secret))
    }

    /// Testo da mostrare: 9 gruppi di 4 caratteri.
    #[must_use]
    pub fn text(&self) -> Zeroizing<String> {
        let mut data = Zeroizing::new(self.0.to_vec());
        data.extend(self.check());
        let mut text = Zeroizing::new(String::with_capacity(2 * data.len()));
        let (mut bits, mut count, mut digits) = (0_u32, 0, 0);
        // Un ultimo gruppo di zeri completa i 180 bit.
        for byte in data.iter().chain(&[0]) {
            bits = bits << 8 | u32::from(*byte);
            count += 8;
            while count >= 5 && digits < Self::DIGITS {
                if digits > 0 && digits % GROUP == 0 {
                    text.push('-');
                }
                count -= 5;
                text.push(DIGITS[(bits >> count) as usize & 31].into());
                digits += 1;
            }
        }
        text
    }

    /// Legge il testo scritto dall'utente. Non contano maiuscole, spazi e trattini.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut data = Zeroizing::new(Vec::with_capacity(SECRET + CHECK + 1));
        let (mut bits, mut count, mut digits) = (0_u32, 0, 0);
        for character in text.chars() {
            let character = match character.to_ascii_uppercase() {
                ' ' | '-' => continue,
                'O' => '0',
                'I' | 'L' => '1',
                character => character,
            };
            let value = DIGITS
                .iter()
                .position(|digit| char::from(*digit) == character)?;
            bits = bits << 5 | value as u32;
            count += 5;
            digits += 1;
            if count >= 8 {
                count -= 8;
                data.push((bits >> count) as u8);
            }
        }
        // Restano 4 bit, sempre nulli.
        if digits != Self::DIGITS || bits & 0xf != 0 {
            return None;
        }
        let (secret, check) = data.split_first_chunk::<SECRET>()?;
        let key = Self(Zeroizing::new(*secret));
        (check == key.check()).then_some(key)
    }

    const DIGITS: usize = ((SECRET + CHECK) * 8).div_ceil(5);

    fn check(&self) -> [u8; CHECK] {
        let hash = crypto::derive(&self.0, b"controllo");
        [hash[0], hash[1]]
    }

    pub(crate) fn key(&self) -> Key {
        self.derive(b"recupero")
    }

    /// Chiave per un altro uso. Da una non si ricava quella di un altro uso.
    #[must_use]
    pub fn derive(&self, purpose: &[u8]) -> Zeroizing<[u8; 32]> {
        crypto::derive(&self.0, purpose)
    }
}

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RecoveryKey")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(seed: u8) -> RecoveryKey {
        let mut next = seed;
        RecoveryKey::generate(&mut |bytes| {
            for byte in bytes {
                next = next.wrapping_mul(29).wrapping_add(71);
                *byte = next;
            }
            Ok(())
        })
        .unwrap()
    }

    #[test]
    fn text_is_readable() {
        for seed in 0..=255 {
            let key = key(seed);
            let text = key.text();
            let groups: Vec<&str> = text.split('-').collect();
            assert_eq!(groups.len(), 9);
            assert!(groups.iter().all(|group| group.len() == GROUP));
            for text in [
                text.to_string(),
                text.to_lowercase(),
                text.replace('-', " "),
                text.replace('-', "").replace('0', "o").replace('1', "l"),
            ] {
                assert_eq!(RecoveryKey::parse(&text).unwrap().0, key.0);
            }
        }
    }

    #[test]
    fn mistakes_are_found() {
        let text = key(1).text();
        assert!(RecoveryKey::parse("").is_none());
        assert!(RecoveryKey::parse(&text[1..]).is_none());
        assert!(RecoveryKey::parse(&format!("{}0", *text)).is_none());
        assert!(RecoveryKey::parse(&text.replacen('-', "?", 1)).is_none());
        // Il controllo ha 16 bit: sbagliando un carattere ne sfugge al massimo uno ogni 65.536.
        let mut found = 0;
        let mut total = 0;
        for index in 0..text.len() {
            for digit in DIGITS {
                let mut changed = text.as_bytes().to_vec();
                if changed[index] == b'-' || changed[index] == *digit {
                    continue;
                }
                changed[index] = *digit;
                total += 1;
                let changed = String::from_utf8(changed).unwrap();
                found += usize::from(RecoveryKey::parse(&changed).is_none());
            }
        }
        assert_eq!(total, 36 * 31);
        assert!(total - found <= 1);
    }
}

//! Password conservate come risultato di Argon2id.

use alloc::vec::Vec;
use core::fmt;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use nova_identity_protocol::{MAX_PASSWORD, MIN_PASSWORD};

/// Byte casuali che rendono diverse due password uguali.
pub const SALT: usize = 16;
const HASH: usize = 32;
/// KiB di memoria e passaggi: il minimo consigliato da OWASP per Argon2id con un solo thread.
const MEMORY: u32 = 19 << 10;
const PASSES: u32 = 2;
/// Costi oltre i quali un file alterato potrebbe bloccare il servizio.
const MAX_MEMORY: u32 = 4 * MEMORY;
const MAX_PASSES: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordError {
    /// Non rispetta le regole per una password nuova.
    Unsuitable,
    /// La memoria è esaurita.
    Memory,
}

/// Risultato da cui non si può ricavare la password. I costi restano con lui: si potranno aumentare
/// senza perdere quelle esistenti.
#[derive(Clone, PartialEq, Eq)]
pub struct Password {
    memory: u32,
    passes: u32,
    salt: [u8; SALT],
    hash: [u8; HASH],
}

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Password")
    }
}

impl Password {
    /// `salt` deve essere casuale e diverso ogni volta.
    pub fn new(user: &str, text: &str, salt: [u8; SALT]) -> Result<Self, PasswordError> {
        let is_suitable = text.len() <= MAX_PASSWORD
            && text.chars().count() >= MIN_PASSWORD
            && !text.eq_ignore_ascii_case(user);
        if !is_suitable {
            return Err(PasswordError::Unsuitable);
        }
        Self::with_cost(text, salt, MEMORY, PASSES)
    }

    pub(crate) fn with_cost(
        text: &str,
        salt: [u8; SALT],
        memory: u32,
        passes: u32,
    ) -> Result<Self, PasswordError> {
        Ok(Self {
            memory,
            passes,
            salt,
            hash: derive(text, &salt, memory, passes)?,
        })
    }

    /// Password che nessuno conosce: controllarla richiede lo stesso tempo di una vera.
    #[must_use]
    pub fn unknown() -> Self {
        Self {
            memory: MEMORY,
            passes: PASSES,
            salt: [0; SALT],
            hash: [0; HASH],
        }
    }

    pub fn verify(&self, text: &str) -> Result<bool, PasswordError> {
        let hash = derive(text, &self.salt, self.memory, self.passes)?;
        // Confronta sempre tutti i byte.
        let pairs = hash.iter().zip(&self.hash);
        Ok(pairs.fold(0, |difference, (a, b)| difference | (a ^ b)) == 0)
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        let mut fields = text.split(',');
        let ("argon2id", memory, passes, salt, hash, None) = (
            fields.next()?,
            fields.next()?.parse().ok()?,
            fields.next()?.parse().ok()?,
            from_hex(fields.next()?)?,
            from_hex(fields.next()?)?,
            fields.next(),
        ) else {
            return None;
        };
        let is_allowed = (8..=MAX_MEMORY).contains(&memory) && (1..=MAX_PASSES).contains(&passes);
        is_allowed.then_some(Self {
            memory,
            passes,
            salt,
            hash,
        })
    }
}

/// Forma scritta sul disco.
impl fmt::Display for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "argon2id,{},{},", self.memory, self.passes)?;
        write_hex(formatter, &self.salt)?;
        formatter.write_str(",")?;
        write_hex(formatter, &self.hash)
    }
}

fn derive(text: &str, salt: &[u8], memory: u32, passes: u32) -> Result<[u8; HASH], PasswordError> {
    // Le regole di `parse` escludono parametri non validi: resta la memoria.
    let error = |_| PasswordError::Memory;
    let parameters = Params::new(memory, passes, 1, Some(HASH)).map_err(error)?;
    let count = parameters.block_count();
    let mut blocks: Vec<Block> = Vec::new();
    blocks
        .try_reserve_exact(count)
        .map_err(|_| PasswordError::Memory)?;
    blocks.resize(count, Block::default());
    let mut hash = [0; HASH];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, parameters)
        .hash_password_into_with_memory(text.as_bytes(), salt, &mut hash, &mut blocks)
        .map_err(error)?;
    Ok(hash)
}

fn write_hex(formatter: &mut fmt::Formatter<'_>, data: &[u8]) -> fmt::Result {
    data.iter()
        .try_for_each(|byte| write!(formatter, "{byte:02x}"))
}

fn from_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut data = [0; N];
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    if pairs.len() != N || !rest.is_empty() {
        return None;
    }
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    for (byte, [high, low]) in data.iter_mut().zip(pairs) {
        *byte = digit(*high)? << 4 | digit(*low)?;
    }
    Some(data)
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn results_match_the_reference() {
        // Dalle prove dell'implementazione di riferimento di Argon2, versione 1.3.
        let expected = "09316115d5cf24ed5a15a31a3ba326e5cf32edc24702987c02b6566f61913cf7";
        let hash = derive("password", b"somesalt", 1 << 16, 2).unwrap();
        assert_eq!(from_hex(expected), Some(hash));
    }

    #[test]
    fn only_the_right_password_is_accepted() {
        let password = Password::new("mario", "corretta è questa", [1; SALT]).unwrap();
        assert_eq!(password.verify("corretta è questa"), Ok(true));
        for wrong in ["", "corretta è quest", "Corretta è questa"] {
            assert_eq!(password.verify(wrong), Ok(false));
        }
        assert_eq!(Password::unknown().verify("corretta è questa"), Ok(false));
        let other = Password::new("mario", "corretta è questa", [2; SALT]).unwrap();
        assert_ne!(password.hash, other.hash);
    }

    #[test]
    fn unsuitable_passwords_are_refused() {
        let long = "x".repeat(MAX_PASSWORD + 1);
        // Sette caratteri, anche se i byte sono di più.
        for text in ["", "breve", "èèèèèèè", "Francesca", &long] {
            let result = Password::new("francesca", text, [0; SALT]);
            assert_eq!(result, Err(PasswordError::Unsuitable));
        }
    }

    #[test]
    fn the_written_form_is_strict() {
        let password = Password::with_cost("segreta", [0xa5; SALT], 8, 1).unwrap();
        let text = password.to_string();
        assert!(text.starts_with("argon2id,8,1,a5a5"));
        assert!(!format!("{password:?}").contains("a5"));
        assert_eq!(Password::parse(&text), Some(password));
        for bad in [
            "",
            "argon2id",
            &text[..text.len() - 1],
            &format!("{text},"),
            &text.replace("argon2id", "argon2i"),
            &text.replace(",8,", ",7,"),
            &text.replace(",8,", ",4000000,"),
            &text.replace(",1,", ",0,"),
            &text.replace(",1,", ",11,"),
            &text.replace("a5", "A5"),
        ] {
            assert_eq!(Password::parse(bad), None, "{bad}");
        }
    }
}

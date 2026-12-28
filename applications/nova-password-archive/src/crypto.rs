//! Cifratura e chiave ricavata dalla password, con le librerie già usate dal sistema.

use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

use crate::{Error, Random, SALT};

pub(crate) type Key = Zeroizing<[u8; 32]>;

const NONCE: usize = 24;
/// Byte aggiunti dalla cifratura per riconoscere le modifiche.
const TAG: usize = 16;
/// Byte di una chiave cifrata.
pub(crate) const WRAPPED: usize = NONCE + 32 + TAG;

/// A che cosa serve una parte cifrata.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Purpose {
    Password = 1,
    Recovery = 2,
    Content = 3,
}

/// Quanto costa ogni tentativo di indovinare la password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cost {
    /// KiB di memoria.
    pub(crate) memory: u32,
    pub(crate) passes: u32,
}

impl Cost {
    /// Memoria e passaggi della seconda scelta consigliata dalla RFC 9106, con un solo thread. È più di quanto usa
    /// l'accesso al sistema: questo file può finire su un disco esterno, dove i tentativi non si possono limitare.
    pub(crate) const NEW: Self = Self {
        memory: 64 << 10,
        passes: 3,
    };

    /// Un file alterato non deve né indebolire la password né bloccare il programma.
    pub(crate) fn is_acceptable(self) -> bool {
        (Self::LEAST..=2 * Self::NEW.memory).contains(&self.memory)
            && (1..=10).contains(&self.passes)
    }

    #[cfg(not(test))]
    const LEAST: u32 = Self::NEW.memory;
    /// Le prove usano poca memoria per durare meno.
    #[cfg(test)]
    const LEAST: u32 = 64;
}

pub(crate) fn from_password(password: &str, salt: &[u8; SALT], cost: Cost) -> Result<Key, Error> {
    let error = |_| Error::Memory;
    let mut key = Key::default();
    let parameters = Params::new(cost.memory, cost.passes, 1, Some(key.len())).map_err(error)?;
    let count = parameters.block_count();
    let mut blocks: Vec<Block> = Vec::new();
    blocks.try_reserve_exact(count).map_err(|_| Error::Memory)?;
    blocks.resize(count, Block::default());
    Argon2::new(Algorithm::Argon2id, Version::V0x13, parameters)
        .hash_password_into_with_memory(password.as_bytes(), salt, &mut *key, &mut blocks)
        .map_err(error)?;
    Ok(key)
}

pub(crate) fn encrypt(
    key: &Key,
    context: &[u8],
    data: &[u8],
    random: Random<'_>,
) -> Result<Vec<u8>, Error> {
    let mut nonce = [0; NONCE];
    random(&mut nonce).map_err(|_| Error::Random)?;
    let payload = Payload {
        msg: data,
        aad: context,
    };
    let encrypted = XChaCha20Poly1305::new((&**key).into()).encrypt(&XNonce::from(nonce), payload);
    // Fallisce solo oltre 256 GiB.
    let encrypted = encrypted.map_err(|_| Error::Limit)?;
    Ok([&nonce, &*encrypted].concat())
}

/// `None` se la chiave è un'altra o i dati sono alterati.
pub(crate) fn decrypt(key: &Key, context: &[u8], data: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let (nonce, message) = data.split_first_chunk::<NONCE>()?;
    let payload = Payload {
        msg: message,
        aad: context,
    };
    let content = XChaCha20Poly1305::new((&**key).into()).decrypt(&XNonce::from(*nonce), payload);
    content.ok().map(Zeroizing::new)
}

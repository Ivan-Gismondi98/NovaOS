//! Dalla frase alla chiave dei dati.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;

use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use aes::{Aes256, Block as AesBlock};
use argon2::{Algorithm, Argon2, Block, Params, Version};
use hmac::Hmac;
use nova_vfs::SECTOR;
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

use crate::Error;

/// Le due chiavi di AES-256-XTS.
pub const KEY: usize = 64;
pub(crate) const HASH: usize = 32;
pub(crate) const SALT: usize = 32;
/// Parti in cui si divide una chiave sul disco: se se ne perde una sola, la chiave non si ricava più. Così basta poco per
/// eliminarla, anche se il disco ne conserva una copia altrove.
pub(crate) const STRIPES: usize = 4000;
pub(crate) const SPLIT: usize = KEY * STRIPES;

/// Valori oltre i quali un disco preparato apposta terrebbe occupato il computer.
const MAX_PASSES: u32 = 64;
const MAX_LANES: u32 = 8;
const MAX_ITERATIONS: u32 = 20_000_000;

/// Blocchi di AES elaborati insieme: `aes` è molto più veloce che con uno alla volta.
const TOGETHER: usize = 32;

/// AES per i dati: lo stesso risultato, con le istruzioni che il processore offre.
enum Engine {
    Processor(Box<nova_processor_aes::Aes256>),
    Ordinary(Box<Aes256>),
}

/// AES-256-XTS di IEEE 1619, per lunghezze multiple di un blocco: i settori lo sono sempre.
pub(crate) struct Cipher {
    data: Engine,
    /// Cifra il numero del settore, da cui dipende ogni suo blocco.
    tweak: Aes256,
}

impl Cipher {
    pub(crate) fn new(key: &[u8; KEY]) -> Self {
        let (halves, _) = key.as_chunks::<{ KEY / 2 }>();
        let data = match nova_processor_aes::Aes256::new(&halves[0]) {
            Some(data) => Engine::Processor(Box::new(data)),
            None => Engine::Ordinary(Box::new(Aes256::new(&halves[0].into()))),
        };
        Self {
            data,
            tweak: Aes256::new(&halves[1].into()),
        }
    }

    pub(crate) fn encrypt(&self, sector: u64, data: &mut [u8]) {
        self.transform(sector, data, |blocks| match &self.data {
            Engine::Processor(data) => data.encrypt(blocks),
            Engine::Ordinary(data) => {
                let blocks = AesBlock::cast_slice_from_core_mut(blocks);
                data.encrypt_blocks(blocks);
            }
        });
    }

    pub(crate) fn decrypt(&self, sector: u64, data: &mut [u8]) {
        self.transform(sector, data, |blocks| match &self.data {
            Engine::Processor(data) => data.decrypt(blocks),
            Engine::Ordinary(data) => {
                let blocks = AesBlock::cast_slice_from_core_mut(blocks);
                data.decrypt_blocks(blocks);
            }
        });
    }

    fn transform(&self, sector: u64, data: &mut [u8], action: impl Fn(&mut [[u8; 16]])) {
        let mut tweak = AesBlock::from(u128::from(sector).to_le_bytes());
        self.tweak.encrypt_block(&mut tweak);
        let mut tweak = u128::from_le_bytes(tweak.into());
        let (blocks, _) = data.as_chunks_mut::<16>();
        for blocks in blocks.chunks_mut(TOGETHER) {
            let mut tweaks = [0; TOGETHER];
            for (block, place) in blocks.iter_mut().zip(&mut tweaks) {
                *place = tweak;
                combine_block(block, tweak);
                // Moltiplica per x nel campo di XTS.
                tweak = tweak << 1 ^ if tweak >> 127 == 1 { 0x87 } else { 0 };
            }
            action(blocks);
            for (block, tweak) in blocks.iter_mut().zip(tweaks) {
                combine_block(block, tweak);
            }
        }
    }
}

fn combine_block(block: &mut [u8; 16], tweak: u128) {
    *block = (u128::from_le_bytes(*block) ^ tweak).to_le_bytes();
}

/// La chiave dei dati. Non si salva mai: sul disco è sempre cifrata.
#[derive(Clone, PartialEq, Eq)]
pub struct VolumeKey(pub(crate) Zeroizing<[u8; KEY]>);

impl fmt::Debug for VolumeKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Un registro non deve contenerla.
        formatter.write_str("VolumeKey")
    }
}

impl VolumeKey {
    /// Per consegnarla a un altro processo. Chi la riceve la controlla con [`crate::Header::accepts`].
    #[must_use]
    pub fn from_bytes(bytes: &[u8; KEY]) -> Self {
        Self(Zeroizing::new(*bytes))
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8; KEY] {
        &self.0
    }
}

// Per `Cost::for_this_computer`. La memoria è in KiB.
const LARGEST_MEMORY: u32 = 256 << 10;
const SMALLEST_MEMORY: u32 = 64 << 10;
const SMALLEST_PASSES: u32 = 3;
const WANTED: Duration = Duration::from_secs(1);

/// Quanto costa provare una frase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    /// KiB di memoria.
    pub memory: u32,
    pub passes: u32,
}

impl Cost {
    /// Circa un secondo per ogni frase su questo computer, con al massimo `max_memory` KiB. `now` è un orologio che non torna
    /// indietro.
    ///
    /// La memoria conta più dei passaggi, perché è ciò che costa di più a chi prova molte frasi insieme. Da 64 MiB e tre
    /// passaggi, i valori minimi consigliati da RFC 9106, non si scende: un computer lento impiega di più.
    pub fn for_this_computer(
        max_memory: u32,
        mut now: impl FnMut() -> Duration,
    ) -> Result<Self, Error> {
        if max_memory < SMALLEST_MEMORY {
            return Err(Error::Memory);
        }
        let mut memory = max_memory.min(LARGEST_MEMORY);
        loop {
            let once = Self { memory, passes: 1 };
            let start = now();
            Derivation::argon2(once, vec![0; SALT]).derive(b"misura", memory)?;
            let elapsed = now().saturating_sub(start).max(Duration::from_millis(1));
            if elapsed * SMALLEST_PASSES > WANTED * 2 && memory > SMALLEST_MEMORY {
                memory = (memory / 2).max(SMALLEST_MEMORY);
                continue;
            }
            let passes = (WANTED.as_millis() / elapsed.as_millis()) as u32;
            return Ok(Self {
                memory,
                passes: passes.clamp(SMALLEST_PASSES, MAX_PASSES),
            });
        }
    }
}

/// Calcolo che ricava una chiave da una frase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Derivation {
    Argon2 {
        /// Argon2id. Altrimenti Argon2i, delle prime versioni di `cryptsetup`.
        is_hybrid: bool,
        cost: Cost,
        lanes: u32,
        salt: Vec<u8>,
    },
    Pbkdf2 {
        iterations: u32,
        salt: Vec<u8>,
    },
}

impl Derivation {
    pub(crate) fn argon2(cost: Cost, salt: Vec<u8>) -> Self {
        Self::Argon2 {
            is_hybrid: true,
            cost,
            lanes: 1,
            salt,
        }
    }

    /// `max_memory` è in KiB.
    pub(crate) fn derive(
        &self,
        secret: &[u8],
        max_memory: u32,
    ) -> Result<Zeroizing<[u8; KEY]>, Error> {
        let mut key = Zeroizing::new([0; KEY]);
        match self {
            Self::Pbkdf2 { iterations, salt } => {
                stretch(secret, salt, *iterations, &mut *key)?;
            }
            Self::Argon2 {
                is_hybrid,
                cost,
                lanes,
                salt,
            } => {
                if cost.passes > MAX_PASSES || *lanes > MAX_LANES {
                    return Err(Error::Unsupported);
                }
                if cost.memory > max_memory {
                    return Err(Error::Memory);
                }
                let parameters = Params::new(cost.memory, cost.passes, *lanes, Some(KEY))
                    .map_err(|_| Error::Unsupported)?;
                let count = parameters.block_count();
                let mut blocks: Vec<Block> = Vec::new();
                blocks.try_reserve_exact(count).map_err(|_| Error::Memory)?;
                blocks.resize(count, Block::default());
                let algorithm = if *is_hybrid {
                    Algorithm::Argon2id
                } else {
                    Algorithm::Argon2i
                };
                let result = Argon2::new(algorithm, Version::V0x13, parameters)
                    .hash_password_into_with_memory(secret, salt, &mut *key, &mut blocks);
                blocks.iter_mut().for_each(Zeroize::zeroize);
                result.map_err(|_| Error::Unsupported)?;
            }
        }
        Ok(key)
    }
}

/// PBKDF2 con HMAC-SHA-256.
pub(crate) fn stretch(
    secret: &[u8],
    salt: &[u8],
    iterations: u32,
    output: &mut [u8],
) -> Result<(), Error> {
    if !(1..=MAX_ITERATIONS).contains(&iterations) {
        return Err(Error::Unsupported);
    }
    pbkdf2::pbkdf2::<Hmac<Sha256>>(secret, salt, iterations, output).map_err(|_| Error::Unsupported)
}

/// Divide la chiave e cifra le parti. `noise` è casuale e lungo [`SPLIT`]; diventa il risultato.
pub(crate) fn lock(key: &[u8; KEY], with: &[u8; KEY], noise: &mut [u8]) {
    let (stripes, _) = noise.as_chunks_mut::<KEY>();
    if let Some((last, others)) = stripes.split_last_mut() {
        *last = *mix(others);
        combine(last, key);
    }
    let cipher = Cipher::new(with);
    for (sector, data) in (0..).zip(noise.chunks_mut(SECTOR)) {
        cipher.encrypt(sector, data);
    }
}

/// Il contrario di [`lock`]. Con la chiave sbagliata il risultato è casuale.
pub(crate) fn unlock(split: &mut [u8], with: &[u8; KEY]) -> Zeroizing<[u8; KEY]> {
    let cipher = Cipher::new(with);
    for (sector, data) in (0..).zip(split.chunks_mut(SECTOR)) {
        cipher.decrypt(sector, data);
    }
    let mut key = Zeroizing::new([0; KEY]);
    let (stripes, _) = split.as_chunks::<KEY>();
    if let Some((last, others)) = stripes.split_last() {
        key = mix(others);
        combine(&mut key, last);
    }
    split.zeroize();
    key
}

fn mix(stripes: &[[u8; KEY]]) -> Zeroizing<[u8; KEY]> {
    let mut mixed = Zeroizing::new([0; KEY]);
    for stripe in stripes {
        combine(&mut mixed, stripe);
        for (index, part) in mixed.as_chunks_mut::<HASH>().0.iter_mut().enumerate() {
            *part = Sha256::new()
                .chain_update((index as u32).to_be_bytes())
                .chain_update(&part[..])
                .finalize()
                .into();
        }
    }
    mixed
}

fn combine(target: &mut [u8; KEY], other: &[u8; KEY]) {
    for (byte, other) in target.iter_mut().zip(other) {
        *byte ^= other;
    }
}

/// Confronta sempre tutti i byte.
pub(crate) fn is_same(first: &[u8], second: &[u8]) -> bool {
    first.len() == second.len()
        && first
            .iter()
            .zip(second)
            .fold(0, |difference, (first, second)| {
                difference | (first ^ second)
            })
            == 0
}

/// Memoria per le parti di una chiave.
pub(crate) fn split_area() -> Vec<u8> {
    vec![0; SPLIT]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cost_follows_the_computer() {
        // Un orologio che avanza di tanto a ogni lettura simula computer diversi.
        let cost = |step: u64, memory| {
            let mut time = Duration::ZERO;
            Cost::for_this_computer(memory, || {
                time += Duration::from_millis(step);
                time
            })
        };
        let expected = |memory, passes| Ok(Cost { memory, passes });
        assert_eq!(cost(100, 100 << 10), expected(100 << 10, 10));
        assert_eq!(cost(500, 70 << 10), expected(70 << 10, 3));
        // Troppo lento: meno memoria, ma mai meno del minimo consigliato.
        assert_eq!(cost(5000, 100 << 10), expected(64 << 10, 3));
        assert_eq!(cost(1, 63 << 10), Err(Error::Memory));
    }

    /// Vettore 10 di IEEE 1619-2007, appendice B, riprodotto anche con OpenSSL.
    #[test]
    fn a_known_sector_is_encrypted_as_expected() {
        let mut key = [0; KEY];
        for (half, digits) in key.chunks_mut(32).zip([
            "2718281828459045235360287471352662497757247093699959574966967627",
            "3141592653589793238462643383279502884197169399375105820974944592",
        ]) {
            for (byte, digits) in half.iter_mut().zip(digits.as_bytes().chunks(2)) {
                let digits = core::str::from_utf8(digits).unwrap_or_default();
                *byte = u8::from_str_radix(digits, 16).unwrap_or_default();
            }
        }
        let plain: Vec<u8> = (0..SECTOR).map(|index| index as u8).collect();
        let first = [
            0x1c, 0x3b, 0x3a, 0x10, 0x2f, 0x77, 0x03, 0x86, 0xe4, 0x83, 0x6c, 0x99, 0xe3, 0x70,
            0xcf, 0x9b,
        ];
        // Con le istruzioni del processore, se ci sono, e senza.
        let half = key[..KEY / 2].try_into().unwrap_or([0; KEY / 2]);
        let ordinary = Engine::Ordinary(Box::new(Aes256::new(&half.into())));
        for engine in [None, Some(ordinary)] {
            let mut cipher = Cipher::new(&key);
            if let Some(engine) = engine {
                cipher.data = engine;
            }
            let mut data = plain.clone();
            cipher.encrypt(0xff, &mut data);
            assert_eq!(data[..16], first);
            assert_eq!(Sha256::digest(&data)[..4], [0xe9, 0x7e, 0x97, 0x4f]);
            cipher.decrypt(0xff, &mut data);
            assert_eq!(data, plain);
        }
    }
}

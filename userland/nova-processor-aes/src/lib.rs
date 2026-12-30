//! AES-256 con le istruzioni del processore.
//!
//! I servizi di NOVA OS si compilano senza registri vettoriali, quindi le librerie di cifratura vi usano solo istruzioni
//! ordinarie, circa dieci volte più lente. Il kernel però conserva quei registri per ogni programma (decisione 0052): qui
//! li usa codice assembly, che dichiara quali modifica.
//!
//! **Solo per i programmi:** il kernel non conserva i registri vettoriali durante il proprio lavoro.

#![no_std]

#[cfg(target_arch = "x86_64")]
mod x86_64;
#[cfg(target_arch = "x86_64")]
use x86_64 as arch;

#[cfg(not(target_arch = "x86_64"))]
mod missing;
#[cfg(not(target_arch = "x86_64"))]
use missing as arch;

use zeroize::Zeroize;

pub type Block = [u8; 16];

/// Una chiave per ogni passaggio, e quella iniziale.
const KEYS: usize = 15;
/// Blocchi elaborati insieme: il processore ne inizia uno mentre finisce gli altri.
const TOGETHER: usize = 8;

/// Una chiave pronta per l'uso.
pub struct Aes256 {
    encryption: [Block; KEYS],
    decryption: [Block; KEYS],
}

impl Aes256 {
    /// `None` se il processore non ha queste istruzioni.
    #[must_use]
    pub fn new(key: &[u8; 32]) -> Option<Self> {
        if !arch::is_available() {
            return None;
        }
        // FIPS 197, paragrafo 5.2.
        let mut words = [0; KEYS * 4];
        for (word, bytes) in words.iter_mut().zip(key.as_chunks().0) {
            *word = u32::from_le_bytes(*bytes);
        }
        let mut constant = 1;
        for index in 8..words.len() {
            let mut word = words[index - 1];
            if index % 8 == 0 {
                word = arch::substitute(word).rotate_right(8) ^ constant;
                constant <<= 1;
            } else if index % 8 == 4 {
                word = arch::substitute(word);
            }
            words[index] = words[index - 8] ^ word;
        }
        let mut encryption = [[0; 16]; KEYS];
        let places = encryption.as_flattened_mut().as_chunks_mut().0;
        for (place, word) in places.iter_mut().zip(&words) {
            *place = word.to_le_bytes();
        }
        words.zeroize();

        // Le stesse in ordine inverso; a quelle interne serve un calcolo in più.
        let mut decryption = encryption;
        decryption.reverse();
        for key in &mut decryption[1..KEYS - 1] {
            arch::invert(key);
        }
        Some(Self {
            encryption,
            decryption,
        })
    }

    pub fn encrypt(&self, blocks: &mut [Block]) {
        each(blocks, |blocks| arch::encrypt(&self.encryption, blocks));
    }

    pub fn decrypt(&self, blocks: &mut [Block]) {
        each(blocks, |blocks| arch::decrypt(&self.decryption, blocks));
    }
}

impl Drop for Aes256 {
    fn drop(&mut self) {
        self.encryption.zeroize();
        self.decryption.zeroize();
    }
}

fn each(blocks: &mut [Block], action: impl Fn(&mut [Block; TOGETHER])) {
    let (groups, rest) = blocks.as_chunks_mut();
    groups.iter_mut().for_each(&action);
    if !rest.is_empty() {
        let mut group = [[0; 16]; TOGETHER];
        group[..rest.len()].copy_from_slice(rest);
        action(&mut group);
        rest.copy_from_slice(&group[..rest.len()]);
        group.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};

    /// FIPS 197, appendice C.3.
    #[test]
    fn the_standard_example_is_encrypted_as_expected() {
        let Some(cipher) = Aes256::new(&core::array::from_fn(|index| index as u8)) else {
            return;
        };
        let plain = core::array::from_fn(|index| index as u8 * 0x11);
        let mut blocks = [plain];
        cipher.encrypt(&mut blocks);
        let expected = 0x8ea2_b7ca_5167_45bf_eafc_4990_4b49_6089_u128;
        assert_eq!(blocks, [expected.to_be_bytes()]);
        cipher.decrypt(&mut blocks);
        assert_eq!(blocks, [plain]);
    }

    #[test]
    fn results_match_another_library() {
        let mut state = 1_u32;
        let mut random = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (state >> 16) as u8
        };
        for count in (0..40).chain([256]) {
            let key = core::array::from_fn(|_| random());
            let Some(cipher) = Aes256::new(&key) else {
                return;
            };
            let other = aes::Aes256::new(&key.into());
            let mut storage = [[0; 16]; 256];
            let blocks = &mut storage[..count];
            blocks.as_flattened_mut().fill_with(&mut random);
            let plain = storage;
            let blocks = &mut storage[..count];
            cipher.encrypt(blocks);
            for (block, plain) in blocks.iter().zip(&plain) {
                let mut expected = (*plain).into();
                other.encrypt_block(&mut expected);
                assert_eq!(*block, <Block>::from(expected));
                other.decrypt_block(&mut expected);
                assert_eq!(*plain, <Block>::from(expected));
            }
            cipher.decrypt(blocks);
            assert!(storage == plain);
        }
    }
}

// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! ChaCha20-Poly1305 of the RustCrypto project, behind the part of the `ring::aead` interface that
//! `gotatun-noise` uses. Added by NOVA OS: `ring` and `aws-lc-rs` contain C and assembly.

use chacha20poly1305::aead::{AeadInOut, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Tag as Bytes};

use crate::error::Unspecified;

const TAG_LEN: usize = 16;

/// The only algorithm available.
pub struct Algorithm(());

/// ChaCha20-Poly1305 as described in RFC 8439.
pub static CHACHA20_POLY1305: Algorithm = Algorithm(());

/// A key that has not been bound to a use yet. Zeroized on drop.
pub struct UnboundKey(ChaCha20Poly1305);

impl UnboundKey {
    /// Fails if `key` is not 32 bytes long.
    pub fn new(_algorithm: &'static Algorithm, key: &[u8]) -> Result<Self, Unspecified> {
        ChaCha20Poly1305::new_from_slice(key)
            .map(Self)
            .map_err(|_| Unspecified)
    }
}

/// A key for both sealing and opening. The caller must never seal twice with the same nonce.
/// Zeroized on drop.
pub struct LessSafeKey(ChaCha20Poly1305);

impl LessSafeKey {
    /// Binds the key.
    pub fn new(key: UnboundKey) -> Self {
        Self(key.0)
    }

    /// Encrypts `data` in place and returns the authentication tag.
    pub fn seal_in_place_separate_tag(
        &self,
        nonce: Nonce,
        aad: Aad<impl AsRef<[u8]>>,
        data: &mut [u8],
    ) -> Result<Tag, Unspecified> {
        self.0
            .encrypt_inout_detached(&nonce.0.into(), aad.0.as_ref(), data.into())
            .map(Tag)
            .map_err(|_| Unspecified)
    }

    /// Verifies and decrypts `data`, which ends with the tag. Returns the plaintext.
    /// On failure `data` is left encrypted.
    pub fn open_in_place<'data>(
        &self,
        nonce: Nonce,
        aad: Aad<impl AsRef<[u8]>>,
        data: &'data mut [u8],
    ) -> Result<&'data mut [u8], Unspecified> {
        let length = data.len().checked_sub(TAG_LEN).ok_or(Unspecified)?;
        let (data, tag) = data.split_at_mut(length);
        let tag = Bytes::try_from(&*tag).map_err(|_| Unspecified)?;
        self.0
            .decrypt_inout_detached(&nonce.0.into(), aad.0.as_ref(), (&mut *data).into(), &tag)
            .map_err(|_| Unspecified)?;
        Ok(data)
    }
}

/// A value to be used only once with the same key.
pub struct Nonce([u8; 12]);

impl Nonce {
    /// The caller guarantees that the value is unique for the key.
    pub fn assume_unique_for_key(value: [u8; 12]) -> Self {
        Self(value)
    }
}

/// Data authenticated but not encrypted.
pub struct Aad<A>(A);

impl<A: AsRef<[u8]>> Aad<A> {
    /// Wraps the data.
    pub fn from(data: A) -> Self {
        Self(data)
    }
}

/// The authentication tag.
pub struct Tag(Bytes);

impl AsRef<[u8]> for Tag {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAINTEXT: &[u8; 114] =
        b"Ladies and Gentlemen of the class of '99: If I could offer you \
only one tip for the future, sunscreen would be it.";
    const AAD: [u8; 12] = [
        0x50, 0x51, 0x52, 0x53, 0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7,
    ];
    const NONCE: [u8; 12] = [7, 0, 0, 0, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47];
    const START: [u8; 16] = [
        0xd3, 0x1a, 0x8d, 0x34, 0x64, 0x8e, 0x60, 0xdb, 0x7b, 0x86, 0xaf, 0xbc, 0x53, 0xef, 0x7e,
        0xc2,
    ];
    const TAG: [u8; 16] = [
        0x1a, 0xe1, 0x0b, 0x59, 0x4f, 0x09, 0xe2, 0x6a, 0x7e, 0x90, 0x2e, 0xcb, 0xd0, 0x60, 0x06,
        0x91,
    ];

    fn key() -> LessSafeKey {
        let key: [u8; 32] = core::array::from_fn(|index| 0x80 + index as u8);
        LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &key).ok().unwrap())
    }

    /// RFC 8439, section 2.8.2, followed by its tag.
    fn sealed() -> [u8; 130] {
        let mut data = [0; 130];
        data[..114].copy_from_slice(PLAINTEXT);
        let nonce = Nonce::assume_unique_for_key(NONCE);
        let tag = key().seal_in_place_separate_tag(nonce, Aad::from(AAD), &mut data[..114]);
        data[114..].copy_from_slice(tag.ok().unwrap().as_ref());
        data
    }

    #[test]
    fn matches_the_rfc_8439_vector() {
        let mut data = sealed();
        assert_eq!(data[..16], START);
        assert_eq!(data[114..], TAG);
        let nonce = Nonce::assume_unique_for_key(NONCE);
        let plaintext = key().open_in_place(nonce, Aad::from(AAD), &mut data);
        assert_eq!(plaintext.unwrap(), PLAINTEXT);
    }

    #[test]
    fn rejects_any_altered_byte_and_reveals_nothing() {
        for index in 0..130 {
            let mut data = sealed();
            data[index] ^= 1;
            let before = data;
            let nonce = Nonce::assume_unique_for_key(NONCE);
            assert!(
                key()
                    .open_in_place(nonce, Aad::from(AAD), &mut data)
                    .is_err()
            );
            assert_eq!(data, before);
        }
        for length in 0..TAG_LEN {
            let nonce = Nonce::assume_unique_for_key(NONCE);
            let mut data = [0; TAG_LEN];
            assert!(
                key()
                    .open_in_place(nonce, Aad::from([]), &mut data[..length])
                    .is_err()
            );
        }
    }

    #[test]
    fn rejects_keys_of_the_wrong_length() {
        assert!(UnboundKey::new(&CHACHA20_POLY1305, &[0; 31]).is_err());
        assert!(UnboundKey::new(&CHACHA20_POLY1305, &[0; 33]).is_err());
    }
}

//! Cifratura e nomi delle parti.
//!
//! XChaCha20-Poly1305 riconosce ogni modifica; ogni valore cifrato inizia con il proprio numero casuale di
//! 24 byte ed è legato all'archivio, allo scopo e al nome del file che lo contiene.

use blake2::Blake2bMac;
use blake2::digest::{FixedOutput, Update, consts::U32};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

use crate::{Error, Random};

pub(crate) const KEY: usize = 32;
const NONCE: usize = 24;
/// Chiave più lunga di BLAKE2b.
const LONGEST: usize = 64;
/// Byte aggiunti dalla cifratura.
pub(crate) const OVERHEAD: usize = NONCE + 16;
/// Identificativo di un archivio.
pub(crate) const ARCHIVE: usize = 16;

pub type Key = Zeroizing<[u8; KEY]>;

/// Impronta di una parte, che dipende anche dalla chiave: da sola non rivela di quale contenuto si tratti.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct BlockId(pub(crate) [u8; 32]);

/// Un valore cifrato per uno scopo non vale per un altro.
#[derive(Clone, Copy)]
pub(crate) enum Purpose {
    Key,
    Block,
    Copy,
}

/// Ricava una chiave per uno scopo.
pub(crate) fn derive<const N: usize>(secret: &[u8; N], purpose: &[u8]) -> Key {
    Zeroizing::new(hash(secret, purpose))
}

fn hash<const N: usize>(key: &[u8; N], data: &[u8]) -> [u8; 32] {
    const { assert!(N <= LONGEST) };
    // Il resto della chiave è nullo, come prevede BLAKE2b.
    let mut long = Zeroizing::new([0; LONGEST]);
    long[..N].copy_from_slice(key);
    let mut mac = Blake2bMac::<U32>::new((&*long).into());
    mac.update(data);
    mac.finalize_fixed().into()
}

/// Cifra e legge ciò che appartiene a un archivio.
pub(crate) struct Cipher {
    archive: [u8; ARCHIVE],
    names: Key,
    content: XChaCha20Poly1305,
}

impl Cipher {
    pub(crate) fn new(archive: [u8; ARCHIVE], key: &Key) -> Self {
        Self {
            archive,
            names: derive(key, b"nomi"),
            content: XChaCha20Poly1305::new((&*derive(key, b"contenuto")).into()),
        }
    }

    pub(crate) fn name(&self, content: &[u8]) -> BlockId {
        BlockId(hash(&self.names, content))
    }

    fn context(&self, purpose: Purpose, name: &[u8]) -> Vec<u8> {
        let mut context = b"nova-copie 1".to_vec();
        context.extend(self.archive);
        context.push(purpose as u8);
        context.extend(name);
        context
    }

    pub(crate) fn encrypt(
        &self,
        purpose: Purpose,
        name: &[u8],
        content: &[u8],
        random: Random<'_>,
    ) -> Result<Vec<u8>, Error> {
        let mut nonce = [0; NONCE];
        random(&mut nonce)?;
        let payload = Payload {
            msg: content,
            aad: &self.context(purpose, name),
        };
        let encrypted = self.content.encrypt(&XNonce::from(nonce), payload);
        let mut data = Vec::with_capacity(content.len() + OVERHEAD);
        data.extend(nonce);
        // Fallisce solo oltre 256 GiB.
        data.extend(encrypted.map_err(|_| Error::Damaged)?);
        Ok(data)
    }

    pub(crate) fn decrypt(
        &self,
        purpose: Purpose,
        name: &[u8],
        data: &[u8],
    ) -> Option<Zeroizing<Vec<u8>>> {
        let (nonce, message) = data.split_first_chunk::<NONCE>()?;
        let payload = Payload {
            msg: message,
            aad: &self.context(purpose, name),
        };
        let content = self.content.decrypt(&XNonce::from(*nonce), payload);
        content.ok().map(Zeroizing::new)
    }
}

pub(crate) fn to_hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Accetta solo ciò che scrive [`to_hex`].
pub(crate) fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digit = |digit: u8| match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    };
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    let bytes = pairs.iter();
    bytes
        .map(|[high, low]| Some(digit(*high)? << 4 | digit(*low)?))
        .collect()
}

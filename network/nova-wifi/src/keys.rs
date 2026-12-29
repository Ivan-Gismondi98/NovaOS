//! Password e chiavi. Si azzerano da sole e non compaiono mai nei messaggi.

use core::fmt;

use aes::Aes128;
use cmac::Cmac;
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use crate::elements::{Agreement, Ssid};
use crate::frame::Address;
use crate::sae::Secret;

/// Password di una rete, unita al suo nome.
#[derive(Clone)]
pub struct Passphrase {
    /// Per WPA2.
    pub(crate) master: Zeroizing<[u8; 32]>,
    /// Per WPA3. Manca con la chiave in cifre esadecimali, che WPA3 non prevede.
    pub(crate) password: Option<Password>,
}

#[derive(Clone)]
pub(crate) struct Password {
    pub(crate) text: Zeroizing<Vec<u8>>,
    pub(crate) secret: Secret,
}

impl Passphrase {
    /// Da 8 a 63 caratteri ASCII visibili, oppure la chiave intera in 64 cifre esadecimali.
    /// `None` se non è valida.
    ///
    /// Il calcolo è lento di proposito, circa un decimo di secondo.
    #[must_use]
    pub fn new(text: &str, network: &Ssid) -> Option<Self> {
        let text = text.as_bytes();
        let mut key = Zeroizing::new([0; 32]);
        let mut password = None;
        match text.len() {
            8..=63 if text.iter().all(|byte| (b' '..=b'~').contains(byte)) => {
                pbkdf2::pbkdf2::<Hmac<Sha1>>(text, network.as_bytes(), 4096, &mut *key).ok()?;
                password = Some(Password {
                    text: Zeroizing::new(text.to_vec()),
                    secret: Secret::new(network, text),
                });
            }
            64 => {
                for (byte, digits) in key.iter_mut().zip(text.as_chunks::<2>().0) {
                    *byte = digit(digits[0])? << 4 | digit(digits[1])?;
                }
            }
            _ => return None,
        }
        Some(Self {
            master: key,
            password,
        })
    }
}

fn digit(byte: u8) -> Option<u8> {
    u8::try_from(char::from(byte).to_digit(16)?).ok()
}

impl fmt::Debug for Passphrase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Passphrase(nascosta)")
    }
}

/// Con che cosa ci si collega.
#[derive(Clone, Debug)]
pub enum Credentials {
    /// Una rete aperta, scelta di proposito dall'utente.
    None,
    Passphrase(Passphrase),
}

/// Chiavi di una sessione con il punto di accesso.
pub(crate) struct SessionKeys {
    /// Autentica i messaggi delle chiavi.
    pub(crate) confirmation: Zeroizing<[u8; 16]>,
    /// Cifra le chiavi in quei messaggi.
    pub(crate) encryption: Zeroizing<[u8; 16]>,
    /// Cifra i dati.
    pub(crate) traffic: Zeroizing<[u8; 16]>,
}

impl SessionKeys {
    pub(crate) fn derive(
        agreement: Agreement,
        master: &[u8; 32],
        addresses: [Address; 2],
        nonces: [&[u8; 32]; 2],
    ) -> Self {
        let mut context = [0; 76];
        let [first, second] = addresses;
        context[..6].copy_from_slice(&first.min(second).0);
        context[6..12].copy_from_slice(&first.max(second).0);
        let [first, second] = nonces;
        context[12..44].copy_from_slice(first.min(second));
        context[44..].copy_from_slice(first.max(second));

        let mut output = Zeroizing::new([0; 48]);
        let label = b"Pairwise key expansion";
        match agreement {
            Agreement::Sha1 => expand_sha1(master, label, &context, &mut *output),
            Agreement::Sha256 | Agreement::Sae => {
                expand_sha256(master, label, &context, &mut *output);
            }
        }
        let part = |at: usize| {
            let mut key = Zeroizing::new([0; 16]);
            key.copy_from_slice(&output[at..at + 16]);
            key
        };
        Self {
            confirmation: part(0),
            encryption: part(16),
            traffic: part(32),
        }
    }

    /// Codice di autenticazione di un messaggio delle chiavi.
    pub(crate) fn sign(&self, agreement: Agreement, message: &[u8]) -> [u8; 16] {
        match agreement {
            Agreement::Sha1 => {
                let code = hmac::<Hmac<Sha1>>(&*self.confirmation, &[message]);
                let mut short = [0; 16];
                short.copy_from_slice(&code[..16]);
                short
            }
            Agreement::Sha256 | Agreement::Sae => {
                let mut code = <Cmac<Aes128> as KeyInit>::new((&*self.confirmation).into());
                code.update(message);
                code.finalize().into_bytes().into()
            }
        }
    }
}

/// HMAC-SHA256 di `parts` in fila.
pub(crate) fn sign_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    hmac::<Hmac<Sha256>>(key, parts).into()
}

/// Codice di `parts` in fila. Una chiave di qualsiasi lunghezza è ammessa.
fn hmac<M: Mac + KeyInit>(key: &[u8], parts: &[&[u8]]) -> hmac::digest::Output<M> {
    let Ok(mut code) = <M as KeyInit>::new_from_slice(key) else {
        unreachable!("HMAC accetta chiavi di ogni lunghezza");
    };
    for part in parts {
        code.update(part);
    }
    code.finalize().into_bytes()
}

/// La funzione PRF di 802.11, capitolo 12.7.1.2.
pub(crate) fn expand_sha1(key: &[u8], label: &[u8], context: &[u8], output: &mut [u8]) {
    for (counter, chunk) in (0u8..).zip(output.chunks_mut(20)) {
        let mut block = hmac::<Hmac<Sha1>>(key, &[label, &[0], context, &[counter]]);
        chunk.copy_from_slice(&block[..chunk.len()]);
        block.as_mut_slice().zeroize();
    }
}

/// La funzione KDF di 802.11, capitolo 12.7.1.7.2.
pub(crate) fn expand_sha256(key: &[u8], label: &[u8], context: &[u8], output: &mut [u8]) {
    let bits = u16::try_from(output.len() * 8).unwrap_or(u16::MAX);
    for (counter, chunk) in (1u16..).zip(output.chunks_mut(32)) {
        let mut block = hmac::<Hmac<Sha256>>(
            key,
            &[&counter.to_le_bytes(), label, context, &bits.to_le_bytes()],
        );
        chunk.copy_from_slice(&block[..chunk.len()]);
        block.as_mut_slice().zeroize();
    }
}

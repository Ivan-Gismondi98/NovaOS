//! Cifratura CCMP dei dati, con AES-128. Vedere 802.11, capitolo 12.5.3.

use aes::Aes128;
use ccm::Ccm;
use ccm::aead::{AeadInOut, KeyInit};
use ccm::consts::{U8, U13};
use zeroize::Zeroizing;

use crate::frame::{Frame, HEADER, PROTECTED};

/// Byte aggiunti prima dei dati, con il numero del messaggio.
pub(crate) const PREFIX: usize = 8;
/// Codice di autenticazione, dopo i dati.
pub(crate) const CODE: usize = 8;

const HAS_NUMBER: u8 = 0x20;
/// Numero a 48 bit: oltre, la chiave non si può più usare.
const LAST_NUMBER: u64 = (1 << 48) - 1;

type Cipher = Ccm<Aes128, U8, U13>;

/// Chiave con cui si inviano i dati.
pub(crate) struct Sender {
    cipher: Cipher,
    number: u64,
}

impl Sender {
    pub(crate) fn new(key: &[u8; 16]) -> Self {
        Self {
            cipher: Cipher::new(key.into()),
            number: 0,
        }
    }

    /// Cifra ciò che segue `header`. Ogni numero si usa una volta sola: `None` quando finiscono.
    pub(crate) fn seal(&mut self, mut header: Vec<u8>, data: &[u8]) -> Option<Vec<u8>> {
        if self.number == LAST_NUMBER {
            return None;
        }
        self.number += 1;
        header[1] |= PROTECTED.to_be_bytes()[0];
        let frame = Frame::parse(&header)?;
        let (extra, nonce) = (associated(&frame), nonce(&frame, self.number));

        let [_, _, high @ .., low1, low0] = self.number.to_be_bytes();
        let [n5, n4, n3, n2] = high;
        let start = header.len() + PREFIX;
        header.extend([low0, low1, 0, HAS_NUMBER, n2, n3, n4, n5]);
        header.extend(data);
        let code = self
            .cipher
            .encrypt_inout_detached(&nonce.into(), extra.bytes(), (&mut header[start..]).into())
            .ok()?;
        header.extend(code);
        Some(header)
    }
}

/// Chiave con cui si leggono i dati, con l'ultimo numero visto per ogni priorità.
pub(crate) struct Receiver {
    key: Zeroizing<[u8; 16]>,
    cipher: Cipher,
    last: [u64; 16],
}

impl Receiver {
    /// `last` è il numero dell'ultimo messaggio già inviato con questa chiave.
    pub(crate) fn new(key: Zeroizing<[u8; 16]>, last: u64) -> Self {
        Self {
            cipher: Cipher::new((&*key).into()),
            key,
            last: [last; 16],
        }
    }

    /// Vero se la chiave è la stessa. Rimetterla in uso farebbe accettare di nuovo messaggi vecchi.
    pub(crate) fn has_key(&self, key: &[u8; 16]) -> bool {
        // Il confronto riguarda una chiave già autenticata: la durata non aiuta chi attacca.
        *self.key == *key
    }

    /// Dati di un messaggio autentico e nuovo.
    pub(crate) fn open(&mut self, frame: &Frame<'_>) -> Option<Vec<u8>> {
        let ([n0, n1, _, _, n2, n3, n4, n5], rest) = frame.body.split_first_chunk::<PREFIX>()?;
        let (data, code) = rest.split_last_chunk::<CODE>()?;
        let number = u64::from_be_bytes([0, 0, *n5, *n4, *n3, *n2, *n1, *n0]);
        let last = &mut self.last[usize::from(frame.quality.unwrap_or(0) & 0xf)];
        if number <= *last {
            return None;
        }
        let mut data = data.to_vec();
        self.cipher
            .decrypt_inout_detached(
                &nonce(frame, number).into(),
                associated(frame).bytes(),
                data.as_mut_slice().into(),
                code.into(),
            )
            .ok()?;
        *last = number;
        Some(data)
    }
}

/// Quale chiave usa un messaggio cifrato. `None` se manca il numero.
pub(crate) fn key_index(body: &[u8]) -> Option<usize> {
    let flags = *body.get(3)?;
    (flags & HAS_NUMBER != 0).then_some(usize::from(flags >> 6))
}

/// Parte dell'intestazione che si autentica senza cifrarla.
struct Associated {
    bytes: [u8; HEADER],
    length: usize,
}

impl Associated {
    fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

fn associated(frame: &Frame<'_>) -> Associated {
    // Ciò che può cambiare durante la trasmissione non conta: priorità, ripetizione, risparmio.
    let control = frame.control & !0x3870 | PROTECTED;
    let mut bytes = [0; HEADER];
    bytes[..2].copy_from_slice(&control.to_le_bytes());
    bytes[2..8].copy_from_slice(&frame.receiver.0);
    bytes[8..14].copy_from_slice(&frame.transmitter.0);
    bytes[14..20].copy_from_slice(&frame.third.0);
    bytes[20..22].copy_from_slice(&(frame.sequence & 0xf).to_le_bytes());
    let mut length = 22;
    if let Some(quality) = frame.quality {
        bytes[22..].copy_from_slice(&(quality & 0xf).to_le_bytes());
        length = HEADER;
    }
    Associated { bytes, length }
}

fn nonce(frame: &Frame<'_>, number: u64) -> [u8; 13] {
    let mut nonce = [0; 13];
    nonce[0] = u8::try_from(frame.quality.unwrap_or(0) & 0xf).unwrap_or(0);
    nonce[1..7].copy_from_slice(&frame.transmitter.0);
    nonce[7..].copy_from_slice(&number.to_be_bytes()[2..]);
    nonce
}

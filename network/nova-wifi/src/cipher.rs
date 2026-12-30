//! Cifratura CCMP con AES-128 e codici dei messaggi di controllo a più destinatari. Vedere 802.11, capitoli 12.5.3 e
//! 12.5.4.

use aes::Aes128;
use ccm::Ccm;
use ccm::aead::{AeadInOut, KeyInit};
use ccm::consts::{U8, U13};
use cmac::{Cmac, Mac};
use zeroize::Zeroizing;

use crate::frame::{Frame, HEADER, MANAGEMENT, PROTECTED};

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
    /// I messaggi di controllo hanno l'ultimo posto.
    last: [u64; 17],
}

impl Receiver {
    /// `last` è il numero dell'ultimo messaggio già inviato con questa chiave.
    pub(crate) fn new(key: Zeroizing<[u8; 16]>, last: u64) -> Self {
        Self {
            cipher: Cipher::new((&*key).into()),
            key,
            last: [last; 17],
        }
    }

    /// Vero se la chiave è la stessa. Rimetterla in uso farebbe accettare di nuovo messaggi vecchi.
    pub(crate) fn has_key(&self, key: &[u8; 16]) -> bool {
        // Il confronto riguarda una chiave già autenticata: la durata non aiuta chi attacca.
        *self.key == *key
    }

    /// Dati di un messaggio autentico e nuovo.
    pub(crate) fn open(&mut self, frame: &Frame<'_>) -> Option<Vec<u8>> {
        let (number, data) = self.read(frame)?;
        self.accept(place(frame), number).then_some(data)
    }

    /// Numero e dati di un messaggio autentico. Prima di usarlo va accettato con [`Self::accept`], quando tutti quelli
    /// inviati prima sono arrivati: qui si scarta solo ciò che è già certamente vecchio.
    pub(crate) fn read(&self, frame: &Frame<'_>) -> Option<(u64, Vec<u8>)> {
        let ([n0, n1, _, _, n2, n3, n4, n5], rest) = frame.body.split_first_chunk::<PREFIX>()?;
        let (data, code) = rest.split_last_chunk::<CODE>()?;
        let number = u64::from_be_bytes([0, 0, *n5, *n4, *n3, *n2, *n1, *n0]);
        if number <= self.last[place(frame)] {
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
        Some((number, data))
    }

    /// Vero se il numero è nuovo per quella priorità. Da qui in poi non lo è più.
    pub(crate) fn accept(&mut self, priority: usize, number: u64) -> bool {
        let is_new = number > self.last[priority];
        if is_new {
            self.last[priority] = number;
        }
        is_new
    }
}

/// Posto dell'ultimo numero visto, in [`Receiver`].
fn place(frame: &Frame<'_>) -> usize {
    if frame.kind() == MANAGEMENT {
        16
    } else {
        frame.priority()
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
    let changeable = if frame.kind() == MANAGEMENT {
        0x3800
    } else {
        0x3870
    };
    let control = frame.control & !changeable | PROTECTED;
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
    if frame.kind() == MANAGEMENT {
        nonce[0] |= 0x10;
    }
    nonce[1..7].copy_from_slice(&frame.transmitter.0);
    nonce[7..].copy_from_slice(&number.to_be_bytes()[2..]);
    nonce
}

/// Chiave con cui si verificano i messaggi di controllo a più destinatari, che non sono cifrati.
pub(crate) struct Verifier {
    pub(crate) id: [u8; 2],
    key: Zeroizing<[u8; 16]>,
    last: u64,
}

impl Verifier {
    /// Elemento finale: chiave, numero e codice.
    const LENGTH: usize = 18;

    pub(crate) fn new(id: [u8; 2], last: u64, key: Zeroizing<[u8; 16]>) -> Self {
        Self { id, key, last }
    }

    pub(crate) fn has_key(&self, key: &[u8; 16]) -> bool {
        *self.key == *key
    }

    /// Contenuto di un messaggio autentico e nuovo, senza l'elemento finale.
    pub(crate) fn verify<'a>(&mut self, frame: &Frame<'a>) -> Option<&'a [u8]> {
        let (content, last) = frame.body.split_last_chunk::<{ Self::LENGTH }>()?;
        let [76, 16, id0, id1, n0, n1, n2, n3, n4, n5, code @ ..] = last else {
            return None;
        };
        let number = u64::from_le_bytes([*n0, *n1, *n2, *n3, *n4, *n5, 0, 0]);
        if [*id0, *id1] != self.id || number <= self.last {
            return None;
        }
        let control = frame.control & !0x3800;
        let mut expected = <Cmac<Aes128> as KeyInit>::new((&*self.key).into());
        expected.update(&control.to_le_bytes());
        for address in [frame.receiver, frame.transmitter, frame.third] {
            expected.update(&address.0);
        }
        expected.update(&frame.body[..frame.body.len() - code.len()]);
        expected.update(&[0; 8]);
        expected.verify_truncated_left(code).ok()?;
        self.last = number;
        Some(content)
    }
}

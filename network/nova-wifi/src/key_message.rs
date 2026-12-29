//! Messaggi con cui si concordano le chiavi. Vedere 802.11, capitolo 12.7.2.

use crate::elements::Agreement;
use crate::keys::SessionKeys;

pub(crate) const PAIRWISE: u16 = 0x0008;
pub(crate) const INSTALL: u16 = 0x0040;
pub(crate) const NEEDS_ANSWER: u16 = 0x0080;
pub(crate) const SIGNED: u16 = 0x0100;
pub(crate) const SECURE: u16 = 0x0200;
pub(crate) const ENCRYPTED: u16 = 0x1000;
/// Bit che cambiano il significato e che chi si collega non riceve mai.
const NEVER_RECEIVED: u16 = 0x0400 | 0x0800 | 0x2000;

/// Intestazione 802.1X.
const OUTER: usize = 4;
/// Parte fissa, senza l'intestazione.
const FIXED: usize = 95;
const CODE: core::ops::Range<usize> = OUTER + 77..OUTER + 93;

pub(crate) struct KeyMessage<'a> {
    pub(crate) flags: u16,
    pub(crate) counter: u64,
    pub(crate) nonce: &'a [u8; 32],
    /// Ultimo numero già usato con la chiave di gruppo.
    pub(crate) last_number: u64,
    pub(crate) data: &'a [u8],
    bytes: &'a [u8],
}

impl<'a> KeyMessage<'a> {
    pub(crate) fn parse(bytes: &'a [u8], agreement: Agreement) -> Option<Self> {
        let ([_, 3, high, low], body) = bytes.split_first_chunk()? else {
            return None;
        };
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        // Dopo il messaggio ci può essere un riempimento.
        let body = body.get(..length)?;
        let (fixed, data) = body.split_first_chunk::<FIXED>()?;
        let flags = u16::from_be_bytes([fixed[1], fixed[2]]);
        let data_length = usize::from(u16::from_be_bytes([fixed[93], fixed[94]]));
        let is_expected = fixed[0] == 2
            && flags & 7 == version(agreement)
            && flags & NEVER_RECEIVED == 0
            && data_length == data.len();
        if !is_expected {
            return None;
        }
        let [n0, n1, n2, n3, n4, n5, ..] = *fixed[61..].first_chunk::<8>()?;
        Some(Self {
            flags,
            counter: u64::from_be_bytes(*fixed[5..].first_chunk()?),
            nonce: fixed[13..].first_chunk()?,
            last_number: u64::from_le_bytes([n0, n1, n2, n3, n4, n5, 0, 0]),
            data,
            bytes: &bytes[..OUTER + length],
        })
    }

    /// Vero se il messaggio viene da chi conosce le chiavi.
    pub(crate) fn is_authentic(&self, agreement: Agreement, keys: &SessionKeys) -> bool {
        let mut copy = self.bytes.to_vec();
        copy[CODE].fill(0);
        let expected = keys.sign(agreement, &copy);
        // Senza uscire alla prima differenza: la durata non dice quanti byte sono giusti.
        let difference = expected
            .iter()
            .zip(&self.bytes[CODE])
            .fold(0, |sum, (left, right)| sum | (left ^ right));
        core::hint::black_box(difference) == 0
    }
}

/// Un messaggio firmato, pronto da inviare.
pub(crate) fn build(
    agreement: Agreement,
    keys: &SessionKeys,
    flags: u16,
    counter: u64,
    nonce: &[u8; 32],
    data: &[u8],
) -> Vec<u8> {
    let length = u16::try_from(FIXED + data.len()).unwrap_or(u16::MAX);
    let data_length = u16::try_from(data.len()).unwrap_or(u16::MAX);
    let mut bytes = vec![0; OUTER + FIXED];
    bytes[0] = 1;
    bytes[1] = 3;
    bytes[2..4].copy_from_slice(&length.to_be_bytes());
    let body = &mut bytes[OUTER..];
    body[0] = 2;
    body[1..3].copy_from_slice(&(flags | SIGNED | version(agreement)).to_be_bytes());
    body[5..13].copy_from_slice(&counter.to_be_bytes());
    body[13..45].copy_from_slice(nonce);
    body[93..].copy_from_slice(&data_length.to_be_bytes());
    bytes.extend(data);
    let code = keys.sign(agreement, &bytes);
    bytes[CODE].copy_from_slice(&code);
    bytes
}

/// Come si firmano i messaggi: HMAC-SHA1, AES-CMAC, o ciò che prevede l'accordo.
fn version(agreement: Agreement) -> u16 {
    match agreement {
        Agreement::Sha1 => 2,
        Agreement::Sha256 => 3,
        Agreement::Sae => 0,
    }
}

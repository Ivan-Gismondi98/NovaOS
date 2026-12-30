//! Intestazione dei messaggi radio e passaggio da e verso i pacchetti Ethernet.

use core::fmt;

/// Pacchetto Ethernet più lungo: intestazione e 1500 byte.
pub const MAX_ETHERNET: usize = 1514;

pub(crate) const MANAGEMENT: u16 = 0;
pub(crate) const DATA: u16 = 2;

pub(crate) const TO_NETWORK: u16 = 0x0100;
pub(crate) const FROM_NETWORK: u16 = 0x0200;
const MORE_FRAGMENTS: u16 = 0x0400;
pub(crate) const PROTECTED: u16 = 0x4000;
const HAS_HT_CONTROL: u16 = 0x8000;
const FRAGMENT: u16 = 0x000f;
/// Dati con la priorità, che segue l'intestazione.
pub(crate) const HAS_PRIORITY: u16 = 0x0080;

/// Lunghezza dell'intestazione con tre indirizzi e senza priorità.
pub(crate) const HEADER: usize = 24;

/// Tipo Ethernet dei messaggi con cui si concordano le chiavi.
pub(crate) const KEY_MESSAGES: [u8; 2] = [0x88, 0x8e];

/// Precede il tipo Ethernet nei messaggi radio.
const BRIDGE: [u8; 6] = [0xaa, 0xaa, 0x03, 0, 0, 0];

/// Indirizzo di una scheda o di un punto di accesso.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Address(pub [u8; 6]);

impl Address {
    pub const EVERYONE: Self = Self([0xff; 6]);

    /// Indirizzo di una sola scheda, scelto da un computer e non dal costruttore. `random` sono byte casuali.
    #[must_use]
    pub fn local(random: [u8; 6]) -> Self {
        let [first, rest @ ..] = random;
        let [a, b, c, d, e] = rest;
        Self([first & 0xfc | 2, a, b, c, d, e])
    }

    /// Vero se indica più destinatari.
    #[must_use]
    pub fn is_group(self) -> bool {
        self.0[0] & 1 != 0
    }

    pub(crate) fn read(bytes: &[u8]) -> Option<Self> {
        Some(Self(*bytes.first_chunk()?))
    }
}

impl fmt::Display for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, f] = self.0;
        write!(formatter, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}")
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Address({self})")
    }
}

/// Messaggio radio intero, con tre indirizzi.
#[derive(Clone, Copy)]
pub(crate) struct Frame<'a> {
    pub(crate) control: u16,
    pub(crate) receiver: Address,
    pub(crate) transmitter: Address,
    pub(crate) third: Address,
    pub(crate) sequence: u16,
    pub(crate) quality: Option<u16>,
    pub(crate) body: &'a [u8],
}

impl<'a> Frame<'a> {
    /// Nessun messaggio diviso in parti: chi attacca può mescolare parti di messaggi diversi.
    pub(crate) fn parse(bytes: &'a [u8]) -> Option<Self> {
        let (header, mut body) = bytes.split_at_checked(HEADER)?;
        let word = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
        let control = word(0);
        let sequence = word(22);
        let is_version_0 = control & 3 == 0;
        let has_four_addresses = control & (TO_NETWORK | FROM_NETWORK) == TO_NETWORK | FROM_NETWORK;
        if !is_version_0
            || has_four_addresses
            || control & (MORE_FRAGMENTS | HAS_HT_CONTROL) != 0
            || sequence & FRAGMENT != 0
        {
            return None;
        }
        let mut quality = None;
        if control >> 2 & 3 == DATA && control & HAS_PRIORITY != 0 {
            let (value, rest) = body.split_first_chunk()?;
            quality = Some(u16::from_le_bytes(*value));
            body = rest;
        }
        Some(Self {
            control,
            receiver: Address::read(&header[4..])?,
            transmitter: Address::read(&header[10..])?,
            third: Address::read(&header[16..])?,
            sequence,
            quality,
            body,
        })
    }

    pub(crate) fn kind(&self) -> u16 {
        self.control >> 2 & 3
    }

    pub(crate) fn subtype(&self) -> u16 {
        self.control >> 4 & 0xf
    }

    pub(crate) fn is_protected(&self) -> bool {
        self.control & PROTECTED != 0
    }

    /// Priorità dei dati, da 0 a 15.
    pub(crate) fn priority(&self) -> usize {
        usize::from(self.quality.unwrap_or(0) & 0xf)
    }

    /// Più pacchetti in un solo messaggio. Il bit non è autenticato, quindi non ci si può fidare.
    pub(crate) fn is_aggregate(&self) -> bool {
        self.quality.is_some_and(|quality| quality & 0x80 != 0)
    }
}

/// Intestazione senza priorità, con il numero del messaggio.
pub(crate) fn header(control: u16, addresses: [Address; 3], number: u16) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(HEADER);
    bytes.extend(control.to_le_bytes());
    bytes.extend([0; 2]);
    for address in addresses {
        bytes.extend(address.0);
    }
    bytes.extend((number << 4).to_le_bytes());
    bytes
}

/// Messaggio di gestione diretto a un punto di accesso.
pub(crate) fn management(subtype: u16, to: Address, from: Address, number: u16) -> Vec<u8> {
    header(MANAGEMENT << 2 | subtype << 4, [to, from, to], number)
}

/// Contenuto radio di un pacchetto: tipo e dati.
pub(crate) fn encapsulate(kind: [u8; 2], payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(BRIDGE.len() + 2 + payload.len());
    bytes.extend(BRIDGE);
    bytes.extend(kind);
    bytes.extend(payload);
    bytes
}

/// Tipo Ethernet e dati di un contenuto radio.
pub(crate) fn decapsulate(body: &[u8]) -> Option<([u8; 2], &[u8])> {
    let (kind, payload) = body.strip_prefix(&BRIDGE)?.split_first_chunk()?;
    Some((*kind, payload))
}

/// Pacchetto Ethernet. `None` se è troppo lungo o se il tipo è una lunghezza.
pub(crate) fn ethernet(
    to: Address,
    from: Address,
    kind: [u8; 2],
    payload: &[u8],
) -> Option<Vec<u8>> {
    let length = 14 + payload.len();
    if length > MAX_ETHERNET || u16::from_be_bytes(kind) < 0x600 {
        return None;
    }
    let mut bytes = Vec::with_capacity(length);
    bytes.extend(to.0);
    bytes.extend(from.0);
    bytes.extend(kind);
    bytes.extend(payload);
    Some(bytes)
}

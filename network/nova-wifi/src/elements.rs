//! Elementi che descrivono una rete: nome, canale e sicurezza.

use core::fmt;

pub(crate) const SSID: u8 = 0;
pub(crate) const RATES: u8 = 1;
pub(crate) const CHANNEL: u8 = 3;
pub(crate) const RSN: u8 = 48;
pub(crate) const MORE_RATES: u8 = 50;
pub(crate) const HT_OPERATION: u8 = 61;
pub(crate) const VENDOR: u8 = 221;

/// Velocità di 802.11b e g, in unità da 500 kbit/s; quelle con il bit alto sono obbligatorie.
pub(crate) const BASIC_RATES: [u8; 8] = [0x82, 0x84, 0x8b, 0x96, 0x0c, 0x12, 0x18, 0x24];
pub(crate) const EXTENDED_RATES: [u8; 4] = [0x30, 0x48, 0x60, 0x6c];

const STANDARD: [u8; 3] = [0x00, 0x0f, 0xac];
/// Primo WPA, che ha preceduto WPA2.
const OLD_WPA: [u8; 4] = [0x00, 0x50, 0xf2, 0x01];
const CCMP: u8 = 4;
const PROTECTION_REQUIRED: u16 = 0x0040;

/// Elementi di un messaggio, fino al primo incompleto.
pub(crate) struct Elements<'a>(pub(crate) &'a [u8]);

impl<'a> Elements<'a> {
    pub(crate) fn find(self, wanted: u8) -> Option<&'a [u8]> {
        self.into_iter()
            .find_map(|(id, body)| (id == wanted).then_some(body))
    }
}

impl<'a> Iterator for Elements<'a> {
    type Item = (u8, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let ([id, length], rest) = self.0.split_first_chunk()?;
        let (body, rest) = rest.split_at_checked(usize::from(*length))?;
        self.0 = rest;
        Some((*id, body))
    }
}

/// Aggiunge un elemento. I contenuti sono nostri e brevi: oltre 255 byte si tronca.
pub(crate) fn push(bytes: &mut Vec<u8>, id: u8, body: &[u8]) {
    let length = u8::try_from(body.len()).unwrap_or(u8::MAX);
    bytes.extend([id, length]);
    bytes.extend(&body[..usize::from(length)]);
}

/// Nome di una rete: fino a 32 byte, non sempre testo.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ssid(Vec<u8>);

impl Ssid {
    /// `None` se è vuoto o più lungo di 32 byte.
    #[must_use]
    pub fn new(bytes: &[u8]) -> Option<Self> {
        (1..=32)
            .contains(&bytes.len())
            .then(|| Self(bytes.to_vec()))
    }

    /// Nome annunciato da una rete. `None` se è nascosto.
    pub(crate) fn announced(bytes: &[u8]) -> Option<Self> {
        Self::new(bytes).filter(|name| name.0.iter().any(|byte| *byte != 0))
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Da mostrare: ogni parte illeggibile diventa «�», così due nomi diversi non si confondono con
/// caratteri invisibili.
impl fmt::Display for Ssid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for character in String::from_utf8_lossy(&self.0).chars() {
            let is_hidden = character.is_control()
                || matches!(character, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{ad}');
            fmt::Write::write_char(formatter, if is_hidden { '\u{fffd}' } else { character })?;
        }
        Ok(())
    }
}

impl fmt::Debug for Ssid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Ssid({self})")
    }
}

/// Protezione di una rete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    /// Nessuna: chiunque sia vicino legge e modifica ciò che non è cifrato in altro modo.
    Open,
    /// WPA2 con una password.
    Wpa2,
    Unsupported(Unsupported),
}

/// Perché non ci si può collegare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    /// WEP, il primo WPA o TKIP: cifrature superate.
    Obsolete,
    /// Chiede un nome utente, come nelle aziende.
    Enterprise,
    /// Ammette solo WPA3.
    Wpa3,
    /// Un tipo sconosciuto o una descrizione errata.
    Unknown,
}

/// Come si ricavano le chiavi dalla password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Agreement {
    /// WPA2 con SHA-1, il più comune.
    Sha1 = 2,
    /// WPA2 con SHA-256.
    Sha256 = 6,
}

/// Sicurezza ricavata da un annuncio, con l'accordo da usare per WPA2.
pub(crate) fn security(elements: &[u8], has_privacy: bool) -> (Security, Option<Agreement>) {
    if let Some(rsn) = Elements(elements).find(RSN) {
        return match agreement(rsn) {
            Ok(agreement) => (Security::Wpa2, Some(agreement)),
            Err(reason) => (Security::Unsupported(reason), None),
        };
    }
    let has_old_wpa =
        Elements(elements).any(|(id, body)| id == VENDOR && body.starts_with(&OLD_WPA));
    if has_old_wpa || has_privacy {
        (Security::Unsupported(Unsupported::Obsolete), None)
    } else {
        (Security::Open, None)
    }
}

/// Legge l'elemento RSN. I campi finali possono mancare: valgono allora quelli della norma, cioè
/// CCMP e accesso aziendale.
fn agreement(rsn: &[u8]) -> Result<Agreement, Unsupported> {
    let Some(([1, 0], rest)) = rsn.split_first_chunk() else {
        return Err(Unsupported::Unknown);
    };
    let Some((group, rest)) = rest.split_first_chunk::<4>() else {
        return Err(Unsupported::Enterprise);
    };
    let (ciphers, rest) = suites(rest).ok_or(Unsupported::Unknown)?;
    let (agreements, rest) = suites(rest).ok_or(Unsupported::Unknown)?;
    let capabilities = rest
        .first_chunk()
        .map_or(0, |bytes| u16::from_le_bytes(*bytes));

    let ccmp = [0x00, 0x0f, 0xac, CCMP];
    let accepts_ccmp = ciphers.is_empty() || ciphers.contains(&ccmp);
    if *group != ccmp || !accepts_ccmp {
        return Err(if group[..3] == STANDARD && matches!(group[3], 1 | 2 | 5) {
            Unsupported::Obsolete
        } else {
            Unsupported::Unknown
        });
    }
    let has = |kinds: &[u8]| {
        agreements.iter().any(|[first, second, third, kind]| {
            [*first, *second, *third] == STANDARD && kinds.contains(kind)
        })
    };
    if capabilities & PROTECTION_REQUIRED != 0 {
        // La protezione dei messaggi di controllo arriva con WPA3.
        return Err(if has(&[2, 6, 8, 24]) {
            Unsupported::Wpa3
        } else {
            Unsupported::Unknown
        });
    }
    if has(&[Agreement::Sha256 as u8]) {
        Ok(Agreement::Sha256)
    } else if has(&[Agreement::Sha1 as u8]) {
        Ok(Agreement::Sha1)
    } else if has(&[8, 24]) {
        Err(Unsupported::Wpa3)
    } else if agreements.is_empty() || has(&[1, 3, 5, 11, 12, 13]) {
        Err(Unsupported::Enterprise)
    } else {
        Err(Unsupported::Unknown)
    }
}

/// Un elenco preceduto dal numero di voci. Vuoto se l'elemento finisce prima.
fn suites(bytes: &[u8]) -> Option<(&[[u8; 4]], &[u8])> {
    let Some((count, rest)) = bytes.split_first_chunk() else {
        return bytes.is_empty().then_some((&[], &[]));
    };
    let length = usize::from(u16::from_le_bytes(*count)) * 4;
    let (list, rest) = rest.split_at_checked(length)?;
    Some((list.as_chunks().0, rest))
}

/// L'elemento RSN intero con cui si chiede di entrare: solo CCMP e l'accordo scelto.
pub(crate) fn request(agreement: Agreement) -> Vec<u8> {
    let [a, b, c] = STANDARD;
    let mut bytes = Vec::new();
    push(
        &mut bytes,
        RSN,
        &[
            1,
            0,
            a,
            b,
            c,
            CCMP,
            1,
            0,
            a,
            b,
            c,
            CCMP,
            1,
            0,
            a,
            b,
            c,
            agreement as u8,
            0,
            0,
        ],
    );
    bytes
}

//! Elementi che descrivono una rete: nome, canale e sicurezza.

use core::fmt;

pub(crate) const SSID: u8 = 0;
pub(crate) const RATES: u8 = 1;
pub(crate) const CHANNEL: u8 = 3;
pub(crate) const RSN: u8 = 48;
pub(crate) const MORE_RATES: u8 = 50;
pub(crate) const HT_OPERATION: u8 = 61;
pub(crate) const VENDOR: u8 = 221;
/// Altre caratteristiche della sicurezza.
pub(crate) const RSN_EXTENSION: u8 = 244;

/// Velocità di 802.11b e g, in unità da 500 kbit/s; quelle con il bit alto sono obbligatorie.
pub(crate) const BASIC_RATES: [u8; 8] = [0x82, 0x84, 0x8b, 0x96, 0x0c, 0x12, 0x18, 0x24];
pub(crate) const EXTENDED_RATES: [u8; 4] = [0x30, 0x48, 0x60, 0x6c];

const STANDARD: [u8; 3] = [0x00, 0x0f, 0xac];
/// Primo WPA, che ha preceduto WPA2.
const OLD_WPA: [u8; 4] = [0x00, 0x50, 0xf2, 0x01];
const CCMP: u8 = 4;
/// Codici dei messaggi di controllo a più destinatari, con AES-128-CMAC.
const BIP: u8 = 6;
const PROTECTION_REQUIRED: u16 = 0x0040;
const PROTECTION_CAPABLE: u16 = 0x0080;
/// In [`RSN_EXTENSION`]: il punto di WPA3 si ricava in modo diretto.
const DIRECT: u8 = 0x20;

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
    /// WPA3 con una password, anche se la rete accetta ancora chi conosce solo WPA2.
    Wpa3,
    Unsupported(Unsupported),
}

/// Perché non ci si può collegare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    /// WEP, il primo WPA o TKIP: cifrature superate.
    Obsolete,
    /// Chiede un nome utente, come nelle aziende.
    Enterprise,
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
    /// WPA3.
    Sae = 8,
}

/// Ciò che una rete protetta ammette, tra quello che si sa usare.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) wpa2: Option<Agreement>,
    pub(crate) has_wpa3: bool,
    /// Il punto di WPA3 si può ricavare in modo diretto.
    pub(crate) is_direct: bool,
    /// Protegge anche i messaggi di controllo, come quelli che chiudono il collegamento.
    pub(crate) protects: bool,
}

/// Sicurezza ricavata da un annuncio.
pub(crate) fn security(elements: &[u8], has_privacy: bool) -> (Security, Offer) {
    let none = Offer::default();
    if let Some(rsn) = Elements(elements).find(RSN) {
        return match offer(rsn) {
            Ok(offer) => {
                let extension = Elements(elements).find(RSN_EXTENSION);
                let is_direct = extension
                    .is_some_and(|body| body.first().is_some_and(|byte| byte & DIRECT != 0));
                let security = if offer.has_wpa3 {
                    Security::Wpa3
                } else {
                    Security::Wpa2
                };
                (security, Offer { is_direct, ..offer })
            }
            Err(reason) => (Security::Unsupported(reason), none),
        };
    }
    let has_old_wpa =
        Elements(elements).any(|(id, body)| id == VENDOR && body.starts_with(&OLD_WPA));
    if has_old_wpa || has_privacy {
        (Security::Unsupported(Unsupported::Obsolete), none)
    } else {
        (Security::Open, none)
    }
}

/// Legge l'elemento RSN. I campi finali possono mancare: valgono allora quelli della norma, cioè
/// CCMP e accesso aziendale.
fn offer(rsn: &[u8]) -> Result<Offer, Unsupported> {
    let Some(([1, 0], rest)) = rsn.split_first_chunk() else {
        return Err(Unsupported::Unknown);
    };
    let Some((group, rest)) = rest.split_first_chunk::<4>() else {
        return Err(Unsupported::Enterprise);
    };
    let (ciphers, rest) = suites(rest).ok_or(Unsupported::Unknown)?;
    let (agreements, rest) = suites(rest).ok_or(Unsupported::Unknown)?;
    let (capabilities, rest) = match rest.split_first_chunk() {
        Some((bytes, rest)) => (u16::from_le_bytes(*bytes), rest),
        None => (0, rest),
    };
    // Prima dei codici c'è un elenco di chiavi già note, che un annuncio lascia vuoto.
    let codes = rest
        .split_first_chunk::<2>()
        .and_then(|(count, rest)| rest.get(usize::from(u16::from_le_bytes(*count)) * 16..));
    let codes = codes.unwrap_or_default().first_chunk::<4>();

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
    let protects = capabilities & PROTECTION_CAPABLE != 0
        && codes.is_none_or(|codes| *codes == [0x00, 0x0f, 0xac, BIP]);
    if capabilities & PROTECTION_REQUIRED != 0 && !protects {
        return Err(Unsupported::Unknown);
    }
    let wpa2 = if has(&[Agreement::Sha256 as u8]) {
        Some(Agreement::Sha256)
    } else {
        has(&[Agreement::Sha1 as u8]).then_some(Agreement::Sha1)
    };
    // La norma vuole WPA3 sempre con quella protezione.
    let has_wpa3 = protects && has(&[Agreement::Sae as u8]);
    if wpa2.is_some() || has_wpa3 {
        Ok(Offer {
            wpa2,
            has_wpa3,
            is_direct: false,
            protects,
        })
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

/// Gli elementi interi con cui si chiede di entrare: solo CCMP e l'accordo scelto.
pub(crate) fn request(agreement: Agreement, protects: bool, is_direct: bool) -> Vec<u8> {
    let suite = |kind: u8| {
        let [a, b, c] = STANDARD;
        [a, b, c, kind]
    };
    let mut body = vec![1, 0];
    body.extend(suite(CCMP));
    for kind in [CCMP, agreement as u8] {
        body.extend([1, 0]);
        body.extend(suite(kind));
    }
    let capabilities = if protects { PROTECTION_CAPABLE } else { 0 };
    body.extend(capabilities.to_le_bytes());
    if protects {
        body.extend([0, 0]);
        body.extend(suite(BIP));
    }
    let mut bytes = Vec::new();
    push(&mut bytes, RSN, &body);
    if is_direct {
        push(&mut bytes, RSN_EXTENSION, &[DIRECT]);
    }
    bytes
}

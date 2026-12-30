//! Ricerca delle reti vicine.

use crate::elements::{
    BASIC_RATES, CHANNEL, EXTENDED_RATES, Elements, HT_OPERATION, MORE_RATES, Offer, RATES, RSN,
    RSN_EXTENSION, SSID, Security, Ssid, push, security,
};
use crate::frame::{Address, Frame, MANAGEMENT, management};
use crate::high_rates;

/// Quante reti si ricordano: chi attacca può annunciarne senza fine.
pub const MAX_NETWORKS: usize = 128;

const PROBE_REQUEST: u16 = 4;
const PROBE_RESPONSE: u16 = 5;
const BEACON: u16 = 8;
/// Ora, intervallo e caratteristiche prima degli elementi.
const FIXED: usize = 12;
const HAS_PRIVACY: u16 = 0x0010;
const IS_NETWORK: u16 = 0x0001;

/// Come la scheda ha ricevuto un messaggio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reception {
    /// Canale su cui la radio era in ascolto.
    pub channel: u8,
    /// Forza del segnale in dBm: -30 è vicino, -90 al limite.
    pub signal: i8,
}

/// Un punto di accesso. Una rete può averne più di uno, con lo stesso nome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub access_point: Address,
    /// `None` se la rete è nascosta.
    pub ssid: Option<Ssid>,
    pub channel: u8,
    pub signal: i8,
    pub security: Security,
    /// Ammette le velocità di 802.11n.
    pub(crate) has_high_rates: bool,
    pub(crate) offer: Offer,
    pub(crate) rsn: Vec<u8>,
    /// Altre caratteristiche della sicurezza, se annunciate.
    pub(crate) extension: Option<Vec<u8>>,
}

impl Network {
    /// Da un annuncio o dalla risposta a una ricerca. Gli annunci non sono firmati: chiunque può
    /// scriverne uno, e solo il collegamento dimostra che la rete conosce la password.
    pub(crate) fn parse(frame: &Frame<'_>, reception: Reception) -> Option<Self> {
        let is_announcement =
            frame.kind() == MANAGEMENT && matches!(frame.subtype(), BEACON | PROBE_RESPONSE);
        if !is_announcement || frame.transmitter != frame.third || frame.transmitter.is_group() {
            return None;
        }
        let (fixed, elements) = frame.body.split_first_chunk::<FIXED>()?;
        let features = u16::from_le_bytes([fixed[10], fixed[11]]);
        if features & IS_NETWORK == 0 {
            return None;
        }
        // I canali vicini si sentono anche tra loro: vale quello dichiarato.
        let channel = Elements(elements)
            .find(CHANNEL)
            .or_else(|| Elements(elements).find(HT_OPERATION))
            .and_then(|body| body.first().copied())
            .filter(|channel| *channel != 0)
            .unwrap_or(reception.channel);
        let (security, offer) = security(elements, features & HAS_PRIVACY != 0);
        Some(Self {
            access_point: frame.transmitter,
            ssid: Elements(elements).find(SSID).and_then(Ssid::announced),
            channel,
            signal: reception.signal,
            security,
            has_high_rates: high_rates::are_offered(elements),
            offer,
            rsn: Elements(elements).find(RSN).unwrap_or_default().to_vec(),
            extension: Elements(elements).find(RSN_EXTENSION).map(<[u8]>::to_vec),
        })
    }
}

/// Reti trovate in una ricerca.
#[derive(Debug, Default)]
pub struct Scan(Vec<Network>);

impl Scan {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Un messaggio ricevuto durante la ricerca. Quelli che non annunciano una rete si ignorano.
    pub fn receive(&mut self, bytes: &[u8], reception: Reception) {
        let Some(mut network) =
            Frame::parse(bytes).and_then(|frame| Network::parse(&frame, reception))
        else {
            return;
        };
        let is_same = |known: &Network| {
            known.access_point == network.access_point
                && (known.ssid == network.ssid || known.ssid.is_none() || network.ssid.is_none())
        };
        if let Some(at) = self.0.iter().position(is_same) {
            // Una rete nascosta dice il nome solo a chi la cerca, non negli annunci.
            network.ssid = network.ssid.or_else(|| self.0[at].ssid.take());
            self.0[at] = network;
        } else if self.0.len() < MAX_NETWORKS {
            self.0.push(network);
        } else if let Some(weakest) = self.0.iter_mut().min_by_key(|known| known.signal)
            && weakest.signal < network.signal
        {
            *weakest = network;
        }
    }

    /// Reti trovate, dal segnale più forte. A parità di segnale vale il nome: l'elenco non cambia ordine da solo.
    #[must_use]
    pub fn networks(mut self) -> Vec<Network> {
        self.0.sort_by(|one, other| {
            let signal = other.signal.cmp(&one.signal);
            signal.then_with(|| one.ssid.cmp(&other.ssid))
        });
        self.0
    }
}

/// Chiede alle reti vicine di farsi sentire. Con un nome risponde solo quella rete, anche nascosta:
/// chi ascolta scopre però che la si sta cercando.
#[must_use]
pub fn probe_request(own: Address, wanted: Option<&Ssid>) -> Vec<u8> {
    let mut bytes = management(PROBE_REQUEST, Address::EVERYONE, own, 0);
    push(&mut bytes, SSID, wanted.map_or(&[], Ssid::as_bytes));
    push(&mut bytes, RATES, &BASIC_RATES);
    push(&mut bytes, MORE_RATES, &EXTENDED_RATES);
    bytes
}

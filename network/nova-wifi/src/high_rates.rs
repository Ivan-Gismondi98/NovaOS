//! Velocità di 802.11n (HT): che cosa offre la rete e che cosa chiede il computer. Vedere 802.11, capitoli 9.4.2.55 e
//! 19.3.5.

use crate::elements::{Elements, VENDOR, push};

const CAPABILITIES: u8 = 45;
/// Byte dell'elemento, sempre gli stessi.
const LENGTH: usize = 26;
/// Dove comincia l'elenco delle velocità che si sanno ricevere: un bit ciascuna, otto per flusso.
const RATES: usize = 3;
/// La velocità con cui si trasmette è tra le stesse.
const SAME_WHEN_SENDING: usize = RATES + 12;

/// La scheda resta sempre in ascolto con tutte le antenne. Il bit dei canali da 40 MHz resta spento.
const ALWAYS_AWAKE: u16 = 0x000c;
const SHORT_INTERVAL: u16 = 0x0020;

/// Elementi con le priorità dei messaggi, che 802.11n richiede: la domanda e la risposta della rete.
const ASKS_PRIORITIES: [u8; 7] = [0x00, 0x50, 0xf2, 2, 0, 1, 0];
const HAS_PRIORITIES: [u8; 6] = [0x00, 0x50, 0xf2, 2, 1, 1];

/// Ciò che una scheda sa usare di 802.11n, su canali da 20 MHz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HighRates {
    /// Flussi trasmessi insieme, da 1 a 4: ognuno aggiunge fino a 65 Mbit/s.
    pub streams: u8,
    /// Pausa più breve tra un simbolo e l'altro: fino a 72,2 Mbit/s per flusso.
    pub has_short_interval: bool,
    /// Quanto può essere lungo un gruppo di messaggi ricevuto, e quanto distanti quelli che contiene, nella forma di
    /// 802.11, capitolo 9.4.2.55.3.
    pub aggregation: u8,
}

impl HighRates {
    /// Aggiunge gli elementi con cui si chiedono queste velocità.
    pub(crate) fn ask(self, bytes: &mut Vec<u8>) {
        let mut body = [0; LENGTH];
        let short = if self.has_short_interval {
            SHORT_INTERVAL
        } else {
            0
        };
        body[..2].copy_from_slice(&(ALWAYS_AWAKE | short).to_le_bytes());
        body[2] = self.aggregation & 0x1f;
        body[RATES..RATES + usize::from(self.streams.clamp(1, 4))].fill(0xff);
        body[SAME_WHEN_SENDING] = 1;
        push(bytes, CAPABILITIES, &body);
        push(bytes, VENDOR, &ASKS_PRIORITIES);
    }
}

/// Vero se una rete, nel suo annuncio o nella risposta a chi entra, ammette 802.11n con almeno un flusso intero.
pub(crate) fn are_offered(elements: &[u8]) -> bool {
    let has_rates = Elements(elements)
        .find(CAPABILITIES)
        .is_some_and(|body| body.len() >= LENGTH && body[RATES] == 0xff);
    has_rates
        && Elements(elements).any(|(id, body)| id == VENDOR && body.starts_with(&HAS_PRIORITIES))
}

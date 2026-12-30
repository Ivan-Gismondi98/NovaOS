//! Reti conservate tra i segreti dell'utente, e scelta di quella a cui tornare da soli.
//!
//! Ogni segreto ha per nome quello della rete, in esadecimale perché può non essere testo, e contiene un byte di
//! caratteristiche, l'indirizzo con cui il computer si presenta a quella rete e la password. Le reti aperte non si conservano: chiunque può imitarne una.

use std::collections::HashSet;
use std::fmt::Write;
use std::time::Duration;

use nova_secrets_client::{Error, Refusal, Request, Secrets};
use nova_wifi::{Address, Choice, Credentials, Network, Passphrase, Security, Ssid};
use nova_wifi_protocol::MAX_PASSPHRASE;
use zeroize::Zeroizing;

use crate::service::new_address;

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
const IS_HIDDEN: u8 = 1;
const NEEDS_WPA3: u8 = 2;
/// Manca nelle reti conservate prima che ognuna avesse il proprio indirizzo.
const HAS_ADDRESS: u8 = 4;
/// Tra una ricerca automatica e l'altra, e prima di sostituire una scelta dell'utente non riuscita.
const PAUSE: Duration = Duration::from_secs(30);

/// Le reti conservate dall'utente della sessione. Finita quella il servizio dei segreti non risponde più.
pub(crate) struct Memory {
    secrets: Secrets,
    /// Vuoto quando l'utente ha lasciato la rete di proposito.
    next: Option<Duration>,
    /// La ricerca in corso serve a scegliere una rete.
    is_choosing: bool,
    /// Reti che non accettano più la password conservata: non si insiste.
    refused: HashSet<Ssid>,
    /// La prossima rete nascosta da chiamare, una per ricerca.
    turn: usize,
}

/// Rete appena scelta dall'utente: si conserva quando accetta la password.
pub(crate) struct Fresh {
    pub(crate) passphrase: Zeroizing<String>,
}

fn encode(ssid: &Ssid) -> String {
    let mut name = String::new();
    for byte in ssid.as_bytes() {
        // Scrivere in una stringa non può fallire.
        let _ = write!(name, "{byte:02x}");
    }
    name
}

fn decode(name: &str) -> Option<Ssid> {
    let (pairs, []) = name.as_bytes().as_chunks::<2>() else {
        return None;
    };
    let bytes = pairs.iter().map(|pair| {
        let pair = str::from_utf8(pair).ok()?;
        u8::from_str_radix(pair, 16).ok()
    });
    Ssid::new(&bytes.collect::<Option<Vec<u8>>>()?)
}

/// Caratteristiche, indirizzo e password di un segreto.
fn split(value: &[u8]) -> Option<(u8, Option<Address>, &[u8])> {
    let (&flags, rest) = value.split_first()?;
    if flags & HAS_ADDRESS == 0 {
        return Some((flags, None, rest));
    }
    let (address, passphrase) = rest.split_first_chunk()?;
    Some((flags, Some(Address(*address)), passphrase))
}

impl Memory {
    pub(crate) fn new(secrets: Secrets, now: Duration) -> Self {
        Self {
            secrets,
            next: Some(now),
            is_choosing: false,
            refused: HashSet::new(),
            turn: 0,
        }
    }

    /// Nomi delle reti, dalla prima conservata.
    pub(crate) fn list(&self) -> Result<Vec<Ssid>, Error> {
        let mut list = Vec::new();
        for index in 0.. {
            match self.secrets.name(index, TIMEOUT) {
                Ok(name) => list.extend(decode(&name)),
                Err(Error::Refused(Refusal::NotFound)) => break,
                Err(error) => return Err(error),
            }
        }
        Ok(list)
    }

    pub(crate) fn load(&self, ssid: &Ssid) -> Option<Choice> {
        let value = self.secrets.get(&encode(ssid), TIMEOUT).ok()?;
        let (flags, address, text) = split(&value)?;
        let text = str::from_utf8(text).ok()?;
        let passphrase = Passphrase::new(text, ssid)?;
        let choice = Choice {
            ssid: ssid.clone(),
            address: address.or_else(new_address)?,
            credentials: Credentials::Passphrase(passphrase),
            is_hidden: flags & IS_HIDDEN != 0,
            needs_wpa3: flags & NEEDS_WPA3 != 0,
        };
        if address.is_none() {
            self.save(&choice, text);
        }
        Some(choice)
    }

    /// Indirizzo con cui il computer si è già presentato alla rete.
    pub(crate) fn address(&self, ssid: &Ssid) -> Option<Address> {
        let value = self.secrets.get(&encode(ssid), TIMEOUT).ok()?;
        split(&value)?.1
    }

    /// Conserva la rete, che ha appena accettato la password. Se non c'è più posto dimentica la più vecchia.
    pub(crate) fn save(&self, choice: &Choice, passphrase: &str) {
        let mut value = Zeroizing::new(Vec::with_capacity(7 + MAX_PASSPHRASE));
        let hidden = if choice.is_hidden { IS_HIDDEN } else { 0 };
        let wpa3 = if choice.needs_wpa3 { NEEDS_WPA3 } else { 0 };
        value.push(hidden | wpa3 | HAS_ADDRESS);
        value.extend_from_slice(&choice.address.0);
        value.extend_from_slice(passphrase.as_bytes());
        let name = encode(&choice.ssid);
        let put = || {
            let request = Request::Put {
                name: &name,
                value: &value,
            };
            self.secrets.perform(&request, TIMEOUT)
        };
        let mut result = put();
        if result == Err(Error::Refused(Refusal::Limit))
            && let Ok(oldest) = self.secrets.name(0, TIMEOUT)
        {
            result = self
                .secrets
                .perform(&Request::Remove(&oldest), TIMEOUT)
                .and_then(|()| put());
        }
        if let Err(error) = result {
            println!("Rete Wi-Fi non conservata: {error:?}");
        }
    }

    pub(crate) fn forget(&self, ssid: &Ssid) -> Result<(), Error> {
        self.secrets
            .perform(&Request::Remove(&encode(ssid)), TIMEOUT)
    }

    /// L'utente ha scelto una rete: se non funziona ha il tempo di leggere perché.
    pub(crate) fn chosen(&mut self, ssid: &Ssid, now: Duration) {
        self.refused.remove(ssid);
        self.next = Some(now + PAUSE);
        self.is_choosing = false;
    }

    /// L'utente ha dimenticato la rete in uso: se ne sceglie subito un'altra.
    pub(crate) fn resume(&mut self, now: Duration) {
        self.next = Some(now);
    }

    /// L'utente ha lasciato la rete.
    pub(crate) fn stop(&mut self) {
        self.next = None;
        self.is_choosing = false;
    }

    /// La rete non accetta la password.
    pub(crate) fn refuse(&mut self, ssid: Ssid) {
        self.refused.insert(ssid);
    }

    /// Tempo mancante alla prossima ricerca automatica, se nessuna rete è in uso.
    pub(crate) fn wait(&self, now: Duration) -> Option<Duration> {
        self.next.map(|next| next.saturating_sub(now))
    }

    /// Vero se è il momento di cercare le reti per sceglierne una.
    pub(crate) fn must_search(&mut self, now: Duration) -> bool {
        let is_due = self.next.is_some_and(|next| now >= next);
        if is_due {
            self.next = Some(now + PAUSE);
            self.is_choosing = true;
        }
        is_due
    }

    /// Dopo una ricerca: la rete conservata con il segnale più forte, oppure una nascosta da chiamare.
    pub(crate) fn choose(&mut self, networks: &[Network]) -> Option<Choice> {
        if !std::mem::take(&mut self.is_choosing) {
            return None;
        }
        let mut saved = self.list().ok()?;
        saved.retain(|ssid| !self.refused.contains(ssid));
        let is_safe =
            |network: &&Network| matches!(network.security, Security::Wpa2 | Security::Wpa3);
        let near = networks.iter().filter(is_safe);
        let mut near = near.filter_map(|network| network.ssid.as_ref());
        if let Some(ssid) = near.find(|ssid| saved.contains(ssid)) {
            return self.load(ssid);
        }
        let hidden = saved.iter().filter_map(|ssid| self.load(ssid));
        let mut hidden: Vec<_> = hidden.filter(|choice| choice.is_hidden).collect();
        if hidden.is_empty() {
            return None;
        }
        let place = self.turn % hidden.len();
        self.turn += 1;
        Some(hidden.swap_remove(place))
    }
}

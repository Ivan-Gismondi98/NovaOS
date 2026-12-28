//! VPN conservate tra i segreti dell'utente.
//!
//! Ogni segreto contiene poco testo, quindi una configurazione può occuparne più di uno. Il nome di ogni parte è il
//! numero della VPN seguito da quello della parte. La prima si scrive per ultima e si elimina per prima: finché c'è, ci
//! sono anche le altre.

use std::net::IpAddr;
use std::time::Duration;

use nova_secrets_client::{Error as SecretError, MAX_VALUE, Refusal, Request, Secrets};
use nova_vpn_protocol::{Failure, MAX_CONFIGURATION};
use zeroize::Zeroizing;

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
/// Ora che nessuna richiesta ha ancora superato, in secondi dal 1970.
const TIME: &str = "ora";
/// Numero dell'ultima VPN usata e indirizzo a cui si trovava il server.
const LAST: &str = "ultima";

pub(crate) struct Store(pub Secrets);

/// Una VPN conservata. Il testo contiene le chiavi.
pub(crate) struct Stored {
    pub name: String,
    pub text: Zeroizing<Vec<u8>>,
}

/// Numeri di una parte: VPN e posizione.
fn part_of(name: &str) -> Option<(u32, usize)> {
    let (id, part) = name.split_once('.')?;
    Some((id.parse().ok()?, part.parse().ok()?))
}

fn failure(error: SecretError) -> Failure {
    match error {
        SecretError::Refused(Refusal::Locked) => Failure::Locked,
        SecretError::Refused(Refusal::Limit) => Failure::Limit,
        SecretError::Refused(Refusal::NotFound) => Failure::NotFound,
        _ => Failure::Unavailable,
    }
}

impl Store {
    fn parts(&self) -> Result<Vec<(u32, usize)>, Failure> {
        let mut parts = Vec::new();
        for index in 0.. {
            match self.0.name(index, TIMEOUT) {
                Ok(name) => parts.extend(part_of(&name)),
                Err(SecretError::Refused(Refusal::NotFound)) => break,
                Err(error) => return Err(failure(error)),
            }
        }
        Ok(parts)
    }

    /// Numeri delle VPN complete, dalla prima aggiunta.
    pub(crate) fn list(&self) -> Result<Vec<u32>, Failure> {
        let parts = self.parts()?.into_iter();
        let mut list: Vec<_> = parts
            .filter_map(|(id, part)| (part == 0).then_some(id))
            .collect();
        list.sort_unstable();
        Ok(list)
    }

    fn part(&self, id: u32, part: usize) -> Result<Zeroizing<Vec<u8>>, Failure> {
        let name = format!("{id}.{part}");
        self.0.get(&name, TIMEOUT).map_err(failure)
    }

    /// Il primo byte della prima parte dice quante sono.
    pub(crate) fn load(&self, id: u32) -> Result<Stored, Failure> {
        let first = self.part(id, 0)?;
        let (&count, first) = first.split_first().ok_or(Failure::Unavailable)?;
        // Una sola prenotazione: spostando il testo ne resterebbe una copia in memoria.
        let mut content = Zeroizing::new(Vec::with_capacity(usize::from(count) * MAX_VALUE));
        content.extend_from_slice(first);
        for part in 1..usize::from(count) {
            content.extend_from_slice(&self.part(id, part)?);
        }
        let end = content.iter().position(|byte| *byte == b'\n');
        let (name, text) = content.split_at(end.ok_or(Failure::Unavailable)?);
        let name = str::from_utf8(name).map_err(|_| Failure::Unavailable)?;
        Ok(Stored {
            name: name.into(),
            text: Zeroizing::new(text.to_vec()),
        })
    }

    /// La VPN alla posizione indicata, con il suo numero.
    pub(crate) fn entry(&self, index: u32) -> Result<(u32, Stored), Failure> {
        let list = self.list()?;
        let id = *list.get(index as usize).ok_or(Failure::NotFound)?;
        Ok((id, self.load(id)?))
    }

    /// Conserva una VPN e ne restituisce il numero.
    pub(crate) fn add(&self, name: &str, text: &[u8]) -> Result<u32, Failure> {
        let list = self.list()?;
        for id in &list {
            if self.load(*id)?.name == name {
                return Err(Failure::Name);
            }
        }
        // Parti rimaste da un'operazione interrotta.
        for (id, part) in self.parts()? {
            if !list.contains(&id) {
                self.remove_part(id, part)?;
            }
        }
        let id = list
            .last()
            .map_or(Some(1), |last| last.checked_add(1))
            .ok_or(Failure::Limit)?;
        let mut content = Zeroizing::new(Vec::with_capacity(2 + name.len() + text.len()));
        content.push(0);
        content.extend_from_slice(name.as_bytes());
        content.push(b'\n');
        content.extend_from_slice(text);
        let count = content.len().div_ceil(MAX_VALUE);
        content[0] = u8::try_from(count).map_err(|_| Failure::Limit)?;
        for (part, value) in content.chunks(MAX_VALUE).enumerate().rev() {
            let name = format!("{id}.{part}");
            let request = Request::Put { name: &name, value };
            if let Err(error) = self.0.perform(&request, TIMEOUT) {
                for part in part + 1..count {
                    let _ = self.remove_part(id, part);
                }
                return Err(failure(error));
            }
        }
        Ok(id)
    }

    pub(crate) fn remove(&self, id: u32) -> Result<(), Failure> {
        self.remove_part(id, 0)?;
        for (other, part) in self.parts()? {
            if other == id {
                self.remove_part(id, part)?;
            }
        }
        Ok(())
    }

    fn remove_part(&self, id: u32, part: usize) -> Result<(), Failure> {
        let name = format!("{id}.{part}");
        let request = Request::Remove(&name);
        self.0.perform(&request, TIMEOUT).map_err(failure)
    }

    /// Ora da cui devono partire le prossime richieste, per non precedere quelle già inviate.
    pub(crate) fn time(&self) -> Duration {
        let value = self.0.get(TIME, TIMEOUT).ok();
        let bytes = value.and_then(|value| value.as_slice().try_into().ok());
        Duration::from_secs(bytes.map_or(0, u64::from_le_bytes))
    }

    /// Senza, un collegamento può non riuscire se l'orologio torna indietro: non è un motivo per rinunciarvi.
    pub(crate) fn set_time(&self, time: Duration) {
        // Per eccesso: le richieste portano anche le frazioni di secondo.
        let value = (time.as_secs() + 1).to_le_bytes();
        let request = Request::Put {
            name: TIME,
            value: &value,
        };
        if let Err(error) = self.0.perform(&request, TIMEOUT) {
            println!("Ora della VPN non conservata: {error:?}");
        }
    }

    /// Indirizzo del server, se quella è l'ultima VPN usata.
    pub(crate) fn last_address(&self, id: u32) -> Option<IpAddr> {
        let value = self.0.get(LAST, TIMEOUT).ok()?;
        let (last, address) = str::from_utf8(&value).ok()?.split_once(' ')?;
        let address = address.parse().ok()?;
        (last.parse() == Ok(id)).then_some(address)
    }

    pub(crate) fn set_last_address(&self, id: u32, address: IpAddr) {
        let value = format!("{id} {address}");
        let request = Request::Put {
            name: LAST,
            value: value.as_bytes(),
        };
        if let Err(error) = self.0.perform(&request, TIMEOUT) {
            println!("Indirizzo della VPN non conservato: {error:?}");
        }
    }
}

/// Toglie da una configurazione valida ciò che non serve: commenti e righe vuote.
pub(crate) fn compact(text: &[u8]) -> Zeroizing<Vec<u8>> {
    let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    let mut compact = Zeroizing::new(Vec::with_capacity(text.len().min(MAX_CONFIGURATION) + 1));
    for line in text.split(|byte| *byte == b'\n') {
        let line = line.split(|byte| *byte == b'#').next();
        let line = line.unwrap_or_default().trim_ascii();
        if !line.is_empty() {
            compact.extend_from_slice(line);
            compact.push(b'\n');
        }
    }
    compact
}

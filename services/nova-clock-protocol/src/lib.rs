//! Protocollo del servizio che regola data e ora.
//!
//! La data parte da quella dell'orologio del computer, che nessuno modifica: il servizio ne conserva la correzione.
//! Ogni canale dà un solo ruolo. Una sessione può soltanto leggere la correzione; per cambiarla presenta il biglietto
//! che il servizio di identità rilascia a un amministratore, e riceve un altro canale. **Protocollo provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod network;

use alloc::format;
use alloc::string::String;
use core::ops::Range;
use core::time::Duration;

use network::{Failure, State};

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x434c_0002;
/// Nome del servizio.
pub const SERVICE: &str = "orologio";
/// Durata di un canale di amministrazione.
pub const ADMINISTRATION: Duration = Duration::from_secs(5 * 60);
/// Date che si possono scegliere, in secondi dal 1970: dal 2020 al 2099.
pub const DATES: Range<u64> = 1_577_836_800..4_102_444_800;
/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 2 + network::MAX_TEXT;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request<'a> {
    /// Chiede un canale per una sessione. Vale anche per una sessione, che può consegnarlo ad altri.
    OpenSession,
    /// Chi avvia il sistema chiede un evento, segnalato ogni volta che la data cambia.
    Watch,

    // Sessione.
    GetCorrection,
    /// Chiede i server da cui viene la data. Vale anche per [`network::FOLLOWER`].
    GetNetwork,
    /// Chiede un canale di amministrazione, che vale per [`ADMINISTRATION`].
    Administer([u8; 16]),

    // Amministrazione.
    /// Da ora la data è questa, in secondi dal 1970.
    SetDate(u64),
    /// Torna alla data dell'orologio del computer.
    Restore,
    /// Sceglie i server da cui prendere la data, scritti come [`network::read_servers`]. Vuoto per non contattare nessuno.
    SetServers(&'a str),

    // Solo per `network::FOLLOWER`.
    /// Chiede un evento, segnalato quando cambiano i server.
    Follow,
    /// Quanto manca alla data secondo i server, in millisecondi.
    Propose(i64),
    /// Il tentativo non è riuscito.
    Report(Failure),
}

/// Il biglietto non deve finire nei registri.
impl core::fmt::Debug for Request<'_> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "Request({})", self.kind())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Done,
    /// Con un canale.
    Shared,
    /// Con un evento.
    Watching,
    /// Secondi aggiunti alla data dell'orologio del computer.
    Correction(i64),
    Network(State),
    Refused(Refusal),
}

/// Motivo per cui una richiesta non ha avuto effetto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    /// Il canale non dà questo diritto o è scaduto, oppure il biglietto non è valido.
    Denied = 1,
    /// Richiesta non valida, o data fuori da [`DATES`].
    Request,
    /// Un altro servizio non risponde, o il computer non conosce la data.
    Unavailable,
}

impl<'a> Request<'a> {
    fn kind(self) -> u32 {
        match self {
            Self::OpenSession => 1,
            Self::Watch => 2,
            Self::GetCorrection => 10,
            Self::Administer(_) => 11,
            Self::SetDate(_) => 20,
            Self::Restore => 21,
            Self::SetServers(_) => 22,
            Self::GetNetwork => 12,
            Self::Follow => 30,
            Self::Propose(_) => 31,
            Self::Report(_) => 32,
        }
    }

    /// Scrive la richiesta e ne restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        let length = match self {
            Self::Administer(ticket) => write(buffer, ticket),
            // Ciò che non entra non è comunque un elenco valido.
            Self::SetServers(servers) => {
                write(buffer, &servers.as_bytes()[..servers.len().min(MAX_LENGTH)])
            }
            Self::Propose(offset) => write(buffer, &offset.to_le_bytes()),
            Self::Report(failure) => write(buffer, &[*failure as u8]),
            Self::SetDate(seconds) => write(buffer, &seconds.to_le_bytes()),
            Self::OpenSession
            | Self::Watch
            | Self::GetCorrection
            | Self::GetNetwork
            | Self::Restore
            | Self::Follow => 0,
        };
        (self.kind(), length)
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        match (kind, data) {
            (1, []) => Some(Self::OpenSession),
            (2, []) => Some(Self::Watch),
            (10, []) => Some(Self::GetCorrection),
            (11, _) => Some(Self::Administer(data.try_into().ok()?)),
            (20, _) => Some(Self::SetDate(u64::from_le_bytes(data.try_into().ok()?))),
            (12, []) => Some(Self::GetNetwork),
            (21, []) => Some(Self::Restore),
            (22, _) => Some(Self::SetServers(str::from_utf8(data).ok()?)),
            (30, []) => Some(Self::Follow),
            (31, _) => Some(Self::Propose(i64::from_le_bytes(data.try_into().ok()?))),
            (32, [failure]) => Failure::decode(*failure).map(Self::Report),
            _ => None,
        }
    }
}

impl Reply {
    /// Scrive la risposta e ne restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        match self {
            Self::Done => (100, 0),
            Self::Shared => (101, 0),
            Self::Watching => (102, 0),
            Self::Correction(seconds) => (103, write(buffer, &seconds.to_le_bytes())),
            Self::Network(state) => {
                buffer[0] = match state.outcome {
                    None => 0,
                    Some(Ok(())) => 0xff,
                    Some(Err(failure)) => failure as u8,
                };
                let servers = state.servers.as_bytes();
                buffer[1..=servers.len()].copy_from_slice(servers);
                (105, 1 + servers.len())
            }
            Self::Refused(refusal) => (104, write(buffer, &[*refusal as u8])),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (100, []) => Some(Self::Done),
            (101, []) => Some(Self::Shared),
            (102, []) => Some(Self::Watching),
            (103, _) => Some(Self::Correction(i64::from_le_bytes(data.try_into().ok()?))),
            (105, [outcome, servers @ ..]) => Some(Self::Network(State {
                servers: str::from_utf8(servers).ok()?.into(),
                outcome: match outcome {
                    0 => None,
                    0xff => Some(Ok(())),
                    failure => Some(Err(Failure::decode(*failure)?)),
                },
            })),
            (104, [refusal]) => [Refusal::Denied, Refusal::Request, Refusal::Unavailable]
                .into_iter()
                .find(|known| *known as u8 == *refusal)
                .map(Self::Refused),
            _ => None,
        }
    }
}

fn write(buffer: &mut [u8; MAX_LENGTH], data: &[u8]) -> usize {
    buffer[..data.len()].copy_from_slice(data);
    data.len()
}

/// Correzione con cui la data, che ora è `date` con la correzione `current`, diventa `wanted`. `None` se la data scelta
/// non è ammessa.
#[must_use]
pub fn correction(date: u64, current: i64, wanted: u64) -> Option<i64> {
    if !DATES.contains(&wanted) {
        return None;
    }
    let change = i64::try_from(wanted).ok()? - i64::try_from(date).ok()?;
    current.checked_add(change)
}

const KEY: &str = "secondi = ";

/// Contenuto del file con la correzione.
#[must_use]
pub fn write_file(correction: i64) -> String {
    format!("{KEY}{correction}\n")
}

/// Correzione contenuta in un file. `None` se è alterato.
#[must_use]
pub fn read_file(text: &str) -> Option<i64> {
    let number = text.strip_prefix(KEY)?.strip_suffix('\n')?;
    let correction = number.parse().ok()?;
    // Una sola scrittura per ogni valore.
    (write_file(correction) == text).then_some(correction)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_round_trip() {
        let mut buffer = [0; MAX_LENGTH];
        for request in [
            Request::OpenSession,
            Request::Watch,
            Request::GetCorrection,
            Request::Administer([7; 16]),
            Request::SetDate(DATES.start),
            Request::GetNetwork,
            Request::Restore,
            Request::Follow,
            Request::Propose(-1500),
            Request::Report(Failure::TooFar),
        ] {
            let (kind, length) = request.encode(&mut buffer);
            assert_eq!(Request::decode(kind, &buffer[..length]), Some(request));
            assert_eq!(Request::decode(kind, &[0; MAX_LENGTH + 1]), None);
            assert_eq!(Request::decode(kind, &[0; 3]), None);
            assert!(!format!("{request:?}").contains('7'));
        }
        let longest = "a".repeat(network::MAX_TEXT);
        for servers in ["", "ora.prova", &longest] {
            let (kind, length) = Request::SetServers(servers).encode(&mut buffer);
            let read = Request::decode(kind, &buffer[..length]);
            assert_eq!(read, Some(Request::SetServers(servers)));
        }
        for reply in [
            Reply::Done,
            Reply::Shared,
            Reply::Watching,
            Reply::Correction(-3600),
            Reply::Network(State::default()),
            Reply::Network(State {
                servers: longest.clone(),
                outcome: Some(Ok(())),
            }),
            Reply::Network(State {
                servers: "ora.prova".into(),
                outcome: Some(Err(Failure::Network)),
            }),
            Reply::Refused(Refusal::Denied),
            Reply::Refused(Refusal::Request),
            Reply::Refused(Refusal::Unavailable),
        ] {
            let (kind, length) = reply.encode(&mut buffer);
            assert_eq!(Reply::decode(kind, &buffer[..length]), Some(reply));
            assert_eq!(Reply::decode(kind, &[9; 3]), None);
        }
        assert_eq!(Reply::decode(104, &[9]), None);
    }

    #[test]
    fn a_new_correction_replaces_the_previous_one() {
        let date = DATES.start + 1000;
        assert_eq!(correction(date, 0, date + 3600), Some(3600));
        assert_eq!(correction(date + 3600, 3600, date), Some(0));
        assert_eq!(correction(date, -60, date - 60), Some(-120));
        // Anche partendo da una data del tutto sbagliata.
        assert_eq!(
            correction(0, 0, DATES.start),
            Some(DATES.start.cast_signed())
        );
        assert_eq!(correction(date, 0, DATES.start - 1), None);
        assert_eq!(correction(date, 0, DATES.end), None);
        assert_eq!(correction(u64::MAX, 0, date), None);
        assert_eq!(correction(date, i64::MAX, date + 1), None);
    }

    #[test]
    fn altered_files_are_refused() {
        for correction in [0, 3600, -3600, i64::MIN] {
            assert_eq!(read_file(&write_file(correction)), Some(correction));
        }
        for text in [
            "",
            "secondi = 1",
            "secondi = +1\n",
            "secondi = 01\n",
            "secondi = 1\n\n",
        ] {
            assert_eq!(read_file(text), None, "{text:?}");
        }
    }
}

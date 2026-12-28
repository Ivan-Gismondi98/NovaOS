//! Protocollo tra il servizio della VPN e i programmi.
//!
//! Una configurazione passa da una memoria condivisa, che il servizio azzera appena l'ha letta: contiene la chiave
//! segreta. Al suo posto scrive un [`Summary`], ciò che si può mostrare. Le chiavi non tornano mai indietro, nemmeno
//! negli errori.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod summary;

use core::time::Duration;

pub use summary::Summary;

/// Nome del servizio.
pub const SERVICE: &str = "vpn";
/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5650_0001;
/// Spazio per ogni richiesta e ogni risposta.
pub const MAX_LENGTH: usize = 128;
/// Byte di una configurazione, che è anche la dimensione della memoria condivisa.
pub const MAX_CONFIGURATION: usize = 64 * 1024;
/// Byte del nome scelto dall'utente.
pub const MAX_NAME: usize = 64;
/// Byte di un'autorizzazione del servizio di identità.
pub const TICKET: usize = 16;

const OPEN_SESSION: u32 = 1;
const CLOSE_SESSION: u32 = 2;
const SHARE: u32 = 3;
const PREPARE: u32 = 4;
const ADD: u32 = 5;
const DESCRIBE: u32 = 6;
const GET_ENTRY: u32 = 7;
const REMOVE: u32 = 8;
const CONNECT: u32 = 9;
const DISCONNECT: u32 = 10;
const STATE: u32 = 11;

const SHARED: u32 = 1;
const DONE: u32 = 2;
const REFUSED: u32 = 3;
const INVALID: u32 = 4;
const CURRENT: u32 = 5;
const DESCRIBED: u32 = 6;
const ENTRY: u32 = 7;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request<'a> {
    // Chi avvia il sistema.
    /// Inizia la sessione dell'utente indicato, o ne sostituisce i segreti. Con la richiesta arriva il canale verso il
    /// servizio che li conserva.
    OpenSession(&'a str),
    /// La sessione è finita: conclude il collegamento e riapre la rete.
    CloseSession,

    // Chi avvia il sistema e la sessione.
    /// Chiede un canale per la sessione in corso, da consegnare a un altro programma.
    Share,

    // Canale di una sessione.
    /// Legge la configurazione lunga quanto indicato, che si trova nella memoria consegnata con la richiesta. Vale
    /// solo per questo canale, finché [`Self::Add`] non la conserva.
    Prepare(u32),
    /// Conserva l'ultima configurazione letta. Il biglietto dimostra che un amministratore è d'accordo.
    Add {
        ticket: [u8; TICKET],
        name: &'a str,
    },
    /// Riassunto di una VPN conservata, da scrivere nella memoria consegnata con la richiesta.
    Describe(u32),
    /// VPN alla posizione indicata.
    GetEntry(u32),
    /// Elimina una VPN e le sue chiavi. Quella in uso va prima scollegata.
    Remove(u32),
    /// Inizia il collegamento. L'esito si legge con [`Self::State`].
    Connect(u32),
    /// Conclude il collegamento, azzera le chiavi in memoria e riapre la rete.
    Disconnect,
    State,
}

/// Un biglietto non deve finire nei registri: si vede solo il tipo.
impl core::fmt::Debug for Request<'_> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "Request({})", self.kind())
    }
}

fn write(buffer: &mut [u8; MAX_LENGTH], parts: &[&[u8]]) -> Option<usize> {
    let mut length = 0;
    for part in parts {
        let end = length + part.len();
        buffer.get_mut(length..end)?.copy_from_slice(part);
        length = end;
    }
    Some(length)
}

fn number(data: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(data.try_into().ok()?))
}

/// Vero se il nome si può mostrare e distinguere dagli altri.
#[must_use]
pub fn is_valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len()) && name.trim() == name && !name.contains(char::is_control)
}

impl<'a> Request<'a> {
    #[must_use]
    pub const fn kind(&self) -> u32 {
        match self {
            Self::OpenSession(_) => OPEN_SESSION,
            Self::CloseSession => CLOSE_SESSION,
            Self::Share => SHARE,
            Self::Prepare(_) => PREPARE,
            Self::Add { .. } => ADD,
            Self::Describe(_) => DESCRIBE,
            Self::GetEntry(_) => GET_ENTRY,
            Self::Remove(_) => REMOVE,
            Self::Connect(_) => CONNECT,
            Self::Disconnect => DISCONNECT,
            Self::State => STATE,
        }
    }

    /// Scrive la richiesta e ne restituisce la lunghezza, o `None` se un nome è troppo lungo.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> Option<usize> {
        match self {
            Self::CloseSession | Self::Share | Self::Disconnect | Self::State => Some(0),
            Self::OpenSession(name) => write(buffer, &[name.as_bytes()]),
            Self::Add { ticket, name } => write(buffer, &[ticket, name.as_bytes()]),
            Self::Prepare(value)
            | Self::Describe(value)
            | Self::GetEntry(value)
            | Self::Remove(value)
            | Self::Connect(value) => write(buffer, &[&value.to_le_bytes()]),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        match (kind, data) {
            (OPEN_SESSION, name) => Some(Self::OpenSession(str::from_utf8(name).ok()?)),
            (CLOSE_SESSION, []) => Some(Self::CloseSession),
            (SHARE, []) => Some(Self::Share),
            (PREPARE, data) => {
                let length = number(data)?;
                (length as usize <= MAX_CONFIGURATION).then_some(Self::Prepare(length))
            }
            (ADD, data) => {
                let (ticket, name) = data.split_first_chunk()?;
                Some(Self::Add {
                    ticket: *ticket,
                    name: str::from_utf8(name).ok()?,
                })
            }
            (DESCRIBE, data) => number(data).map(Self::Describe),
            (GET_ENTRY, data) => number(data).map(Self::GetEntry),
            (REMOVE, data) => number(data).map(Self::Remove),
            (CONNECT, data) => number(data).map(Self::Connect),
            (DISCONNECT, []) => Some(Self::Disconnect),
            (STATE, []) => Some(Self::State),
            _ => None,
        }
    }
}

/// Che cosa sta facendo il servizio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    /// Nessun collegamento: la rete funziona come sempre.
    #[default]
    Idle = 0,
    /// Cerca l'indirizzo del server. La rete funziona ancora come prima.
    Searching = 1,
    /// Attende la prima risposta del server. Da qui in poi il traffico della VPN non passa altrove.
    Connecting = 2,
    Connected = 3,
    /// Il server non risponde più. Il servizio continua a provare.
    Silent = 4,
    /// Il servizio si è interrotto e il traffico è ancora fermo. Riparte con [`Request::Disconnect`], o con un nuovo
    /// collegamento.
    Blocked = 5,
}

impl Phase {
    const ALL: [Self; 6] = [
        Self::Idle,
        Self::Searching,
        Self::Connecting,
        Self::Connected,
        Self::Silent,
        Self::Blocked,
    ];

    /// Vero se il traffico destinato alla VPN è fermo, perché nessuno lo può trasportare.
    #[must_use]
    pub fn is_stopped(self) -> bool {
        matches!(self, Self::Connecting | Self::Silent | Self::Blocked)
    }
}

/// Perché l'ultimo collegamento non è iniziato, o una richiesta non è stata eseguita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Failure {
    /// Richiesta errata, o non adatta al momento.
    Request = 1,
    /// Il nome del server non si traduce in un indirizzo.
    ServerName = 2,
    /// La rete non permette di raggiungere il server.
    NoNetwork = 3,
    /// La porta indicata dalla configurazione è già in uso.
    Port = 4,
    /// Il servizio di rete non accetta la configurazione.
    Configuration = 5,
    /// Mancano memoria, numeri casuali o un altro servizio.
    Unavailable = 6,
    /// Nessun amministratore ha autorizzato la richiesta, o il canale non dà questo diritto.
    Denied = 7,
    /// I segreti dell'utente non sono aperti.
    Locked = 8,
    /// Il nome non è valido, o un'altra VPN lo usa già.
    Name = 9,
    /// Le VPN conservate occupano già tutto lo spazio.
    Limit = 10,
    /// Quella VPN non c'è.
    NotFound = 11,
}

impl Failure {
    const ALL: [Self; 11] = [
        Self::Request,
        Self::ServerName,
        Self::NoNetwork,
        Self::Port,
        Self::Configuration,
        Self::Unavailable,
        Self::Denied,
        Self::Locked,
        Self::Name,
        Self::Limit,
        Self::NotFound,
    ];

    fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|failure| *failure as u8 == byte)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub phase: Phase,
    /// La VPN in uso, o dell'ultimo tentativo non riuscito.
    pub active: Option<u32>,
    /// Perché l'ultimo collegamento non è iniziato.
    pub failure: Option<Failure>,
    /// Tutto il traffico passa dalla VPN.
    pub is_exclusive: bool,
    /// Byte passati dalla VPN.
    pub sent: u64,
    pub received: u64,
    /// Da quanto sono in uso le chiavi attuali.
    pub last_handshake: Option<Duration>,
}

impl State {
    const LENGTH: usize = 31;

    fn encode(self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[0] = self.phase as u8;
        data[1] = self.failure.map_or(0, |failure| failure as u8);
        data[2] = self.is_exclusive.into();
        // Zero indica che manca.
        data[3..7].copy_from_slice(&self.active.unwrap_or(0).to_le_bytes());
        let age = self.last_handshake.map_or(0, |age| age.as_secs() + 1);
        for (target, value) in
            data[7..]
                .as_chunks_mut::<8>()
                .0
                .iter_mut()
                .zip([self.sent, self.received, age])
        {
            *target = value.to_le_bytes();
        }
        data
    }

    fn decode(data: &[u8]) -> Option<Self> {
        let (&[phase, failure, is_exclusive @ (0 | 1)], rest) = data.split_first_chunk()? else {
            return None;
        };
        let (active, numbers) = rest.split_first_chunk()?;
        let ([sent, received, age], []) = numbers.as_chunks::<8>() else {
            return None;
        };
        let active = u32::from_le_bytes(*active);
        let age = u64::from_le_bytes(*age);
        Some(Self {
            phase: Phase::ALL.into_iter().find(|all| *all as u8 == phase)?,
            active: (active != 0).then_some(active),
            failure: match failure {
                0 => None,
                failure => Some(Failure::from_byte(failure)?),
            },
            is_exclusive: is_exclusive == 1,
            sent: u64::from_le_bytes(*sent),
            received: u64::from_le_bytes(*received),
            last_handshake: age.checked_sub(1).map(Duration::from_secs),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply<'a> {
    /// Con un canale nuovo. Senza, i client sono troppi.
    Shared,
    Done,
    Refused(Failure),
    /// La configurazione è errata, alla riga indicata. Zero se l'errore riguarda tutto il file.
    Invalid(u32),
    State(State),
    /// Nella memoria c'è un [`Summary`] lungo quanto indicato.
    Described(u32),
    /// Una VPN conservata, con il suo numero.
    Entry(u32, &'a str),
}

impl<'a> Reply<'a> {
    /// Scrive la risposta e ne restituisce tipo e lunghezza, o `None` se un nome è troppo lungo.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> Option<(u32, usize)> {
        let (kind, length) = match self {
            Self::Shared => (SHARED, Some(0)),
            Self::Done => (DONE, Some(0)),
            Self::Refused(failure) => (REFUSED, write(buffer, &[&[*failure as u8]])),
            Self::Invalid(line) => (INVALID, write(buffer, &[&line.to_le_bytes()])),
            Self::State(state) => (CURRENT, write(buffer, &[&state.encode()])),
            Self::Described(length) => (DESCRIBED, write(buffer, &[&length.to_le_bytes()])),
            Self::Entry(id, name) => (ENTRY, write(buffer, &[&id.to_le_bytes(), name.as_bytes()])),
        };
        Some((kind, length?))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        match (kind, data) {
            (SHARED, []) => Some(Self::Shared),
            (DONE, []) => Some(Self::Done),
            (REFUSED, &[failure]) => Failure::from_byte(failure).map(Self::Refused),
            (INVALID, data) => number(data).map(Self::Invalid),
            (CURRENT, data) => State::decode(data).map(Self::State),
            (DESCRIBED, data) => {
                let length = number(data)?;
                (length as usize <= MAX_CONFIGURATION).then_some(Self::Described(length))
            }
            (ENTRY, data) => {
                let (id, name) = data.split_first_chunk()?;
                Some(Self::Entry(
                    u32::from_le_bytes(*id),
                    str::from_utf8(name).ok()?,
                ))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    #[test]
    fn requests_survive_the_round_trip() {
        let name = "è".repeat(MAX_NAME / 2);
        for request in [
            Request::OpenSession("ada"),
            Request::CloseSession,
            Request::Share,
            Request::Prepare(0),
            Request::Prepare(MAX_CONFIGURATION as u32),
            Request::Add {
                ticket: [7; TICKET],
                name: &name,
            },
            Request::Describe(1),
            Request::GetEntry(2),
            Request::Remove(3),
            Request::Connect(u32::MAX),
            Request::Disconnect,
            Request::State,
        ] {
            let mut data = [0xff; MAX_LENGTH];
            let length = request.encode(&mut data).unwrap();
            assert!(Request::decode(request.kind(), &data[..length]) == Some(request));
            // Un byte in più non è mai ammesso: nei nomi, questo non è testo.
            assert!(Request::decode(request.kind(), &data[..=length]).is_none());
            assert_eq!(
                format!("{request:?}"),
                format!("Request({})", request.kind())
            );
        }
        let too_long = (MAX_CONFIGURATION as u32 + 1).to_le_bytes();
        assert!(Request::decode(PREPARE, &too_long).is_none());
        assert!(Request::decode(ADD, &[0; TICKET - 1]).is_none());
        assert!(Request::decode(99, &[]).is_none());
        let long = "x".repeat(MAX_LENGTH + 1);
        let request = Request::OpenSession(&long);
        assert_eq!(request.encode(&mut [0; MAX_LENGTH]), None);
    }

    #[test]
    fn replies_survive_the_round_trip() {
        let check = |reply: Reply<'_>| {
            let mut data = [0xff; MAX_LENGTH];
            let (kind, length) = reply.encode(&mut data).unwrap();
            assert_eq!(Reply::decode(kind, &data[..length]), Some(reply));
            assert_eq!(Reply::decode(kind, &data[..=length]), None);
        };
        check(Reply::Shared);
        check(Reply::Done);
        check(Reply::Invalid(7));
        check(Reply::Described(MAX_CONFIGURATION as u32));
        check(Reply::Entry(3, "Ufficio"));
        for failure in Failure::ALL {
            check(Reply::Refused(failure));
        }
        for phase in Phase::ALL {
            for failure in [None, Some(Failure::Port)] {
                for age in [None, Some(0), Some(100)] {
                    check(Reply::State(State {
                        phase,
                        active: age.map(|age| age as u32 + 1),
                        failure,
                        is_exclusive: age.is_some(),
                        sent: 1,
                        received: u64::MAX,
                        last_handshake: age.map(Duration::from_secs),
                    }));
                }
            }
        }
    }

    #[test]
    fn wrong_values_are_refused() {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = Reply::State(State::default()).encode(&mut data).unwrap();
        for (index, value) in [(0, 6), (1, 12), (2, 2)] {
            let mut wrong = data;
            wrong[index] = value;
            assert_eq!(Reply::decode(kind, &wrong[..length]), None);
        }
        let too_long = (MAX_CONFIGURATION as u32 + 1).to_le_bytes();
        assert_eq!(Reply::decode(DESCRIBED, &too_long), None);
        assert_eq!(Reply::decode(REFUSED, &[0]), None);
        assert_eq!(Reply::decode(99, &[]), None);
    }

    #[test]
    fn names_can_be_shown() {
        assert!(is_valid_name("Ufficio di Rómà"));
        let long = "x".repeat(MAX_NAME + 1);
        for name in ["", " ", "a ", "a\nb", &long] {
            assert!(!is_valid_name(name), "{name:?}");
        }
    }
}

//! Messaggi del servizio dei segreti. **Protocollo provvisorio.**
//!
//! Un canale dà un solo ruolo: identità, sistema, sessione o applicazione. I segreti di un'applicazione
//! si raggiungono solo dal suo canale, che la sessione chiede e le consegna.

#![no_std]
#![forbid(unsafe_code)]

#[cfg(test)]
extern crate alloc;

use nova_permissions::{Application, Owner, Profile};
use zeroize::Zeroizing;

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5345_0001;
/// Nome del servizio.
pub const SERVICE: &str = "segreti";
/// Byte di una chiave.
pub const KEY: usize = 32;
/// Chiave che si azzera quando non serve più.
pub type Key = Zeroizing<[u8; KEY]>;
/// Byte del nome di un segreto.
pub const MAX_NAME: usize = 64;
/// Byte di un segreto.
pub const MAX_VALUE: usize = 768;
/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 1 + MAX_NAME + MAX_VALUE;

#[derive(Clone, PartialEq, Eq)]
pub enum Request<'a> {
    // Servizio di identità.
    /// La password dell'utente è corretta, e questa è la chiave che ne deriva. Da ora vale solo lei.
    Unlock {
        user: u32,
        key: Key,
    },
    /// La password sta per cambiare: finché non arriva [`Self::Unlock`] valgono entrambe le chiavi.
    AddKey {
        user: u32,
        old: Key,
        new: Key,
    },
    /// L'utente è stato eliminato.
    Delete(u32),

    // Chi avvia il sistema.
    OpenSession(Owner),
    /// Alla fine dell'ultima sessione di un utente i suoi segreti si chiudono.
    CloseSession(u32),
    /// Come [`Self::OpenSession`], con i soli segreti che un servizio del sistema conserva per l'utente.
    OpenService {
        user: u32,
        name: &'a str,
    },

    // Canale di una sessione.
    /// Chiede un canale con i soli segreti di un'applicazione.
    ShareApplication(Application<'a>),
    /// Elimina tutti i segreti dell'utente, anche se non si possono aprire.
    Erase,

    // Sessione e applicazioni, ognuna per i propri segreti.
    Status,
    Get(&'a str),
    Put {
        name: &'a str,
        value: &'a [u8],
    },
    Remove(&'a str),
    /// Nome alla posizione indicata.
    GetName(u32),
}

/// Le chiavi e i segreti non devono finire nei registri: si vede solo il tipo.
impl core::fmt::Debug for Request<'_> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "Request({})", self.kind())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum State {
    Open,
    /// Serve la password, per esempio perché il servizio è ripartito.
    Locked,
    /// La password è corretta, ma non apre i segreti: un amministratore l'ha sostituita, oppure il
    /// file è alterato. Si può solo ricominciare con [`Request::Erase`].
    Unreadable,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Reply<'a> {
    Done,
    /// Con un canale.
    Shared,
    /// Sessione aperta, con il suo canale.
    Session(u32),
    State(State),
    Value(&'a [u8]),
    Name(&'a str),
    Refused(Refusal),
}

impl core::fmt::Debug for Reply<'_> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Done => formatter.write_str("Done"),
            Self::Shared => formatter.write_str("Shared"),
            Self::Session(id) => write!(formatter, "Session({id})"),
            Self::State(state) => write!(formatter, "State({state:?})"),
            Self::Value(_) => formatter.write_str("Value"),
            Self::Name(name) => write!(formatter, "Name({name:?})"),
            Self::Refused(refusal) => write!(formatter, "Refused({refusal:?})"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    /// Richiesta non valida.
    Request,
    /// Il canale non dà questo diritto.
    Denied,
    /// I segreti non sono aperti: vedere [`Request::Status`].
    Locked,
    Name,
    Limit,
    NotFound,
    /// Il processore non offre numeri casuali.
    Unavailable,
}

const REFUSALS: [Refusal; 7] = [
    Refusal::Request,
    Refusal::Denied,
    Refusal::Locked,
    Refusal::Name,
    Refusal::Limit,
    Refusal::NotFound,
    Refusal::Unavailable,
];

type Buffer = [u8; MAX_LENGTH];

/// Scrive le parti una dopo l'altra.
fn write(buffer: &mut Buffer, parts: &[&[u8]]) -> Option<usize> {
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

fn split_number(data: &[u8]) -> Option<(u32, &[u8])> {
    let (bytes, rest) = data.split_first_chunk()?;
    Some((u32::from_le_bytes(*bytes), rest))
}

fn key(data: &[u8]) -> Option<Key> {
    let key: &[u8; KEY] = data.try_into().ok()?;
    Some(Zeroizing::new(*key))
}

impl<'a> Request<'a> {
    #[must_use]
    pub fn kind(&self) -> u32 {
        match self {
            Self::Unlock { .. } => 1,
            Self::AddKey { .. } => 2,
            Self::Delete(_) => 3,
            Self::OpenSession(_) => 10,
            Self::CloseSession(_) => 11,
            Self::OpenService { .. } => 12,
            Self::ShareApplication(_) => 20,
            Self::Erase => 21,
            Self::Status => 30,
            Self::Get(_) => 31,
            Self::Put { .. } => 32,
            Self::Remove(_) => 33,
            Self::GetName(_) => 34,
        }
    }

    /// Scrive la richiesta e ne restituisce la lunghezza, o `None` se un campo è troppo lungo.
    pub fn encode(&self, buffer: &mut Buffer) -> Option<usize> {
        match self {
            Self::Erase | Self::Status => Some(0),
            Self::Unlock { user, key } => write(buffer, &[&user.to_le_bytes(), &**key]),
            Self::AddKey { user, old, new } => {
                write(buffer, &[&user.to_le_bytes(), &**old, &**new])
            }
            Self::Delete(value) | Self::CloseSession(value) | Self::GetName(value) => {
                write(buffer, &[&value.to_le_bytes()])
            }
            Self::OpenSession(Owner::User(user)) => write(buffer, &[&user.to_le_bytes()]),
            Self::OpenSession(Owner::Guest) => Some(0),
            Self::OpenService { user, name } => {
                write(buffer, &[&user.to_le_bytes(), name.as_bytes()])
            }
            Self::ShareApplication(application) => write(
                buffer,
                &[&[application.profile as u8], application.name.as_bytes()],
            ),
            Self::Get(name) | Self::Remove(name) => write(buffer, &[name.as_bytes()]),
            Self::Put { name, value } => {
                let length = u8::try_from(name.len()).ok()?;
                write(buffer, &[&[length], name.as_bytes(), value])
            }
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        Some(match kind {
            1 => {
                let (user, rest) = split_number(data)?;
                let key = key(rest)?;
                Self::Unlock { user, key }
            }
            2 => {
                let (user, rest) = split_number(data)?;
                let (old, new) = rest.split_at_checked(KEY)?;
                Self::AddKey {
                    user,
                    old: key(old)?,
                    new: key(new)?,
                }
            }
            3 => Self::Delete(number(data)?),
            10 if data.is_empty() => Self::OpenSession(Owner::Guest),
            10 => Self::OpenSession(Owner::User(number(data)?)),
            11 => Self::CloseSession(number(data)?),
            12 => {
                let (user, name) = split_number(data)?;
                let name = str::from_utf8(name).ok()?;
                Self::OpenService { user, name }
            }
            20 => {
                let (profile, name) = data.split_first()?;
                Self::ShareApplication(Application {
                    name: str::from_utf8(name).ok()?,
                    profile: Profile::from_byte(*profile)?,
                })
            }
            21 if data.is_empty() => Self::Erase,
            30 if data.is_empty() => Self::Status,
            31 => Self::Get(str::from_utf8(data).ok()?),
            32 => {
                let (length, rest) = data.split_first()?;
                let (name, value) = rest.split_at_checked(usize::from(*length))?;
                Self::Put {
                    name: str::from_utf8(name).ok()?,
                    value,
                }
            }
            33 => Self::Remove(str::from_utf8(data).ok()?),
            34 => Self::GetName(number(data)?),
            _ => return None,
        })
    }
}

impl<'a> Reply<'a> {
    /// Scrive la risposta e ne restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut Buffer) -> Option<(u32, usize)> {
        let (kind, length) = match self {
            Self::Done => (100, Some(0)),
            Self::Shared => (101, Some(0)),
            Self::Session(id) => (102, write(buffer, &[&id.to_le_bytes()])),
            Self::State(state) => (103, write(buffer, &[&[*state as u8]])),
            Self::Value(value) => (104, write(buffer, &[value])),
            Self::Name(name) => (105, write(buffer, &[name.as_bytes()])),
            Self::Refused(refusal) => (106, write(buffer, &[&[*refusal as u8]])),
        };
        Some((kind, length?))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        let byte = |data: &[u8]| match data {
            [byte] => Some(*byte),
            _ => None,
        };
        Some(match kind {
            100 if data.is_empty() => Self::Done,
            101 if data.is_empty() => Self::Shared,
            102 => Self::Session(number(data)?),
            103 => Self::State(match byte(data)? {
                0 => State::Open,
                1 => State::Locked,
                2 => State::Unreadable,
                _ => return None,
            }),
            104 => Self::Value(data),
            105 => Self::Name(str::from_utf8(data).ok()?),
            106 => Self::Refused(*REFUSALS.get(usize::from(byte(data)?))?),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    #[test]
    fn requests_survive_the_trip() {
        let long = "n".repeat(MAX_NAME);
        let application = Application {
            name: "editor",
            profile: Profile::Restricted,
        };
        for request in [
            Request::Unlock {
                user: 1000,
                key: Zeroizing::new([3; KEY]),
            },
            Request::AddKey {
                user: 1000,
                old: Zeroizing::new([3; KEY]),
                new: Zeroizing::new([4; KEY]),
            },
            Request::Delete(1000),
            Request::OpenSession(Owner::Guest),
            Request::OpenSession(Owner::User(1000)),
            Request::CloseSession(1),
            Request::OpenService {
                user: 1000,
                name: "vpn",
            },
            Request::ShareApplication(application),
            Request::Erase,
            Request::Status,
            Request::Get("gettone"),
            Request::Put {
                name: &long,
                value: &[0xa5; MAX_VALUE],
            },
            Request::Put {
                name: "",
                value: &[],
            },
            Request::Remove("gettone"),
            Request::GetName(4),
        ] {
            let mut buffer = [0; MAX_LENGTH];
            let length = request.encode(&mut buffer).unwrap();
            let decoded = Request::decode(request.kind(), &buffer[..length]);
            assert!(decoded.as_ref() == Some(&request), "{request:?}");
            assert!(!format!("{request:?}").contains("gettone"));
        }
    }

    #[test]
    fn replies_survive_the_trip() {
        let refusals = REFUSALS.into_iter().map(Reply::Refused);
        let states = [State::Open, State::Locked, State::Unreadable].map(Reply::State);
        let replies = [
            Reply::Done,
            Reply::Shared,
            Reply::Session(7),
            Reply::Value(&[1; MAX_VALUE]),
            Reply::Name("gettone"),
        ];
        for reply in replies.into_iter().chain(refusals).chain(states) {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = reply.encode(&mut buffer).unwrap();
            assert_eq!(Reply::decode(kind, &buffer[..length]), Some(reply));
        }
    }

    #[test]
    fn invalid_messages_are_refused() {
        for (kind, data) in [
            (0, &[][..]),
            (1, &[0; 4 + KEY - 1]),
            (1, &[0; 4 + KEY + 1]),
            (2, &[0; 4 + 2 * KEY - 1]),
            (2, &[0; 4 + KEY]),
            (3, &[0; 3]),
            (10, &[0; 5]),
            (12, &[0; 3]),
            (12, &[0, 0, 0, 0, 0xff]),
            (20, &[]),
            (20, &[9, b'a']),
            (21, &[0]),
            (30, &[0]),
            (31, &[0xff]),
            (32, &[]),
            (32, &[3, b'a']),
            (32, &[1, 0xff]),
            (34, &[]),
        ] {
            assert_eq!(Request::decode(kind, data), None, "{kind} {data:?}");
        }
        assert_eq!(Reply::decode(103, &[3]), None);
        assert_eq!(Reply::decode(106, &[7]), None);
        assert_eq!(Reply::decode(106, &[]), None);
    }
}

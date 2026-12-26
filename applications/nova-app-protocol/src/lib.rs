//! Protocollo del gestore delle applicazioni di una sessione.
//!
//! Lo usa la scrivania, che non riceve i canali dei permessi, dei segreti e della rete: può soltanto
//! chiedere di avviare un'applicazione installata, con ciò che l'utente le ha concesso. **Protocollo
//! provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;

use nova_permissions::{Evaluation, Resource, Resources};

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4150_0001;
/// Nome con cui la scrivania trova il gestore.
pub const SERVICE: &str = "applicazioni";
/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 64;

/// Le applicazioni si indicano con l'identificativo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    /// Chiede che cosa può usare un'applicazione e che cosa va ancora chiesto all'utente.
    Evaluate(&'a str),
    /// Registra la risposta dell'utente.
    Choose {
        name: &'a str,
        resource: Resource,
        is_allowed: bool,
        /// Vale anche per le prossime sessioni.
        is_permanent: bool,
    },
    /// Avvia l'applicazione con ciò che risulta concesso ora.
    Launch(&'a str),
    /// Applicazione avviata alla posizione indicata, in ordine di avvio.
    GetRunning(u32),
    /// Ferma subito l'applicazione avviata con questo numero, che può perdere ciò che non ha salvato.
    Stop(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Done,
    Evaluation(Evaluation),
    /// Numero dell'applicazione avviata, mai riusato nella stessa sessione.
    Started(u32),
    Running {
        id: u32,
        name: String,
    },
    Refused(Refusal),
}

/// Arriva quando un'applicazione finisce, senza essere richiesto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended {
    pub id: u32,
    pub outcome: Outcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Ha deciso lei di finire, con questo codice. Zero indica che non ci sono errori.
    Exited(i32),
    /// È stata fermata, dall'utente o da un proprio errore.
    Interrupted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    /// Richiesta non valida.
    Request,
    NotFound,
    /// Manifesto errato, oppure manca qualcosa di cui l'applicazione ha bisogno.
    Application,
    /// È per Linux, e il supporto a quei programmi non è installato.
    Compatibility,
    /// I file sono diversi da quelli firmati.
    Signature,
    /// La scelta non si può fare per questa risorsa.
    Forbidden,
    /// Troppe applicazioni avviate.
    Limit,
    /// Un servizio non risponde, o la memoria è esaurita.
    Unavailable,
}

const REFUSALS: [Refusal; 8] = [
    Refusal::Request,
    Refusal::NotFound,
    Refusal::Application,
    Refusal::Compatibility,
    Refusal::Signature,
    Refusal::Forbidden,
    Refusal::Limit,
    Refusal::Unavailable,
];

type Buffer = [u8; MAX_LENGTH];

/// Scrive prima i byte e poi il nome.
fn write(buffer: &mut Buffer, data: &[u8], name: &str) -> Option<usize> {
    let length = data.len() + name.len();
    let (first, second) = buffer.get_mut(..length)?.split_at_mut(data.len());
    first.copy_from_slice(data);
    second.copy_from_slice(name.as_bytes());
    Some(length)
}

fn flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn number(data: &[u8]) -> Option<u32> {
    data.try_into().ok().map(u32::from_le_bytes)
}

impl<'a> Request<'a> {
    /// Scrive la richiesta e ne restituisce tipo e lunghezza, o `None` se il nome è troppo lungo.
    pub fn encode(&self, buffer: &mut Buffer) -> Option<(u32, usize)> {
        let (kind, length) = match *self {
            Self::Evaluate(name) => (1, write(buffer, &[], name)),
            Self::Choose {
                name,
                resource,
                is_allowed,
                is_permanent,
            } => {
                let data = [resource as u8, is_allowed.into(), is_permanent.into()];
                (2, write(buffer, &data, name))
            }
            Self::Launch(name) => (3, write(buffer, &[], name)),
            Self::GetRunning(index) => (4, write(buffer, &index.to_le_bytes(), "")),
            Self::Stop(id) => (5, write(buffer, &id.to_le_bytes(), "")),
        };
        Some((kind, length?))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        Some(match kind {
            1 => Self::Evaluate(str::from_utf8(data).ok()?),
            2 => {
                let ([resource, is_allowed, is_permanent], name) = data.split_first_chunk()?;
                Self::Choose {
                    name: str::from_utf8(name).ok()?,
                    resource: Resource::from_byte(*resource)?,
                    is_allowed: flag(*is_allowed)?,
                    is_permanent: flag(*is_permanent)?,
                }
            }
            3 => Self::Launch(str::from_utf8(data).ok()?),
            4 => Self::GetRunning(number(data)?),
            5 => Self::Stop(number(data)?),
            _ => return None,
        })
    }
}

impl Reply {
    /// Scrive la risposta e ne restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut Buffer) -> Option<(u32, usize)> {
        let (kind, length) = match self {
            Self::Done => (100, Some(0)),
            Self::Evaluation(evaluation) => {
                let mut data = [0; 16];
                let sets = [
                    evaluation.allowed,
                    evaluation.ask,
                    evaluation.denied,
                    evaluation.session_only,
                ];
                for (target, set) in data.as_chunks_mut::<4>().0.iter_mut().zip(sets) {
                    *target = set.bits().to_le_bytes();
                }
                (101, write(buffer, &data, ""))
            }
            Self::Started(id) => (102, write(buffer, &id.to_le_bytes(), "")),
            Self::Running { id, name } => (103, write(buffer, &id.to_le_bytes(), name)),
            Self::Refused(refusal) => (104, write(buffer, &[*refusal as u8], "")),
        };
        Some((kind, length?))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        Some(match kind {
            100 if data.is_empty() => Self::Done,
            101 => {
                let mut sets = [Resources::default(); 4];
                let (parts, []) = data.as_chunks::<4>() else {
                    return None;
                };
                if parts.len() != sets.len() {
                    return None;
                }
                for (set, bits) in sets.iter_mut().zip(parts) {
                    *set = Resources::from_bits(u32::from_le_bytes(*bits))?;
                }
                let [allowed, ask, denied, session_only] = sets;
                Self::Evaluation(Evaluation {
                    allowed,
                    ask,
                    denied,
                    session_only,
                })
            }
            102 => Self::Started(number(data)?),
            103 => {
                let (id, name) = data.split_first_chunk()?;
                Self::Running {
                    id: u32::from_le_bytes(*id),
                    name: str::from_utf8(name).ok()?.into(),
                }
            }
            104 => {
                let [refusal] = data else {
                    return None;
                };
                Self::Refused(*REFUSALS.get(usize::from(*refusal))?)
            }
            _ => return None,
        })
    }
}

impl Ended {
    pub const KIND: u32 = 200;
    pub const LENGTH: usize = 9;

    #[must_use]
    pub fn encode(self) -> [u8; Self::LENGTH] {
        let (kind, code) = match self.outcome {
            Outcome::Exited(code) => (0, code),
            Outcome::Interrupted => (1, 0),
        };
        let mut data = [kind; Self::LENGTH];
        data[..4].copy_from_slice(&self.id.to_le_bytes());
        data[4..8].copy_from_slice(&code.to_le_bytes());
        data
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let data: &[u8; Self::LENGTH] = data.try_into().ok().filter(|_| kind == Self::KIND)?;
        let (id, rest) = data.split_first_chunk()?;
        let (code, kind) = rest.split_first_chunk()?;
        let outcome = match kind {
            [0] => Outcome::Exited(i32::from_le_bytes(*code)),
            [1] => Outcome::Interrupted,
            _ => return None,
        };
        Some(Self {
            id: u32::from_le_bytes(*id),
            outcome,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_survive_the_round_trip() {
        let long = "x".repeat(32);
        let requests = [
            Request::Evaluate("editor"),
            Request::Choose {
                name: &long,
                resource: Resource::Microphone,
                is_allowed: true,
                is_permanent: false,
            },
            Request::Launch(&long),
            Request::GetRunning(2),
            Request::Stop(u32::MAX),
        ];
        for request in requests {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = request.encode(&mut buffer).unwrap();
            assert_eq!(Request::decode(kind, &buffer[..length]), Some(request));
        }
        let long = "x".repeat(MAX_LENGTH + 1);
        assert_eq!(Request::Launch(&long).encode(&mut [0; MAX_LENGTH]), None);
        for (kind, data) in [
            (1, &b"\xff"[..]),
            (2, b"\x00\x02\x00a"),
            (2, b"\xff\x00\x00a"),
            (4, b"\x00\x00\x00"),
            (5, b"\x00\x00\x00\x00\x00"),
            (6, b""),
        ] {
            assert_eq!(Request::decode(kind, data), None);
        }
    }

    #[test]
    fn replies_survive_the_round_trip() {
        let set = |resource| [resource].into_iter().collect();
        let replies = [
            Reply::Done,
            Reply::Evaluation(Evaluation {
                allowed: set(Resource::Network),
                ask: set(Resource::Screen),
                denied: set(Resource::Camera),
                session_only: set(Resource::Screen),
            }),
            Reply::Started(9),
            Reply::Running {
                id: 1,
                name: "editor".into(),
            },
        ];
        for reply in replies.into_iter().chain(REFUSALS.map(Reply::Refused)) {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = reply.encode(&mut buffer).unwrap();
            assert_eq!(Reply::decode(kind, &buffer[..length]), Some(reply.clone()));
            if !matches!(reply, Reply::Running { .. }) {
                assert_eq!(Reply::decode(kind, &buffer[..length + 1]), None);
            }
        }
        assert_eq!(Reply::decode(104, &[8]), None);
    }

    #[test]
    fn endings_survive_the_round_trip() {
        for outcome in [Outcome::Exited(-1), Outcome::Interrupted] {
            let ended = Ended { id: 7, outcome };
            assert_eq!(Ended::decode(Ended::KIND, &ended.encode()), Some(ended));
            assert_eq!(Ended::decode(100, &ended.encode()), None);
        }
        assert_eq!(Ended::decode(Ended::KIND, &[2; Ended::LENGTH]), None);
        assert_eq!(Ended::decode(Ended::KIND, &[0; 8]), None);
    }
}

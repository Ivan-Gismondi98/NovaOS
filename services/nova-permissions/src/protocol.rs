//! Messaggi del servizio dei permessi. **Protocollo provvisorio.**
//!
//! Un canale dà un solo ruolo: quello del sistema apre le sessioni, quello di una sessione riguarda
//! solo il suo utente, quello di amministrazione modifica il firewall e quello del servizio di rete lo legge.
//! Le applicazioni non ne ricevono: ottengono direttamente ciò che è concesso.

use alloc::string::{String, ToString};

use core::time::Duration;

use nova_supervision::is_valid_name;

use crate::choices::{Choice, Error, Owner};
use crate::firewall::{self, MAX_RULE, MAX_SERVER_NAME, NameServer, Place, Router, Rule};
use crate::policy::{Evaluation, Profile, Resource, Resources};

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5045_0001;
/// Nome del servizio.
pub const SERVICE: &str = "permessi";
/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 16 + MAX_RULE;
// Anche il server dei nomi, con l'indirizzo più lungo.
const _: () = assert!(4 + 40 + MAX_SERVER_NAME <= MAX_LENGTH);
/// Durata di un canale di amministrazione.
pub const ADMINISTRATION: Duration = Duration::from_secs(300);

/// Applicazione a cui si riferisce una richiesta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Application<'a> {
    pub name: &'a str,
    pub profile: Profile,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    // Chi avvia il sistema.
    OpenSession(Owner),
    /// Dimentica le scelte che valevano per la sessione con questo numero.
    CloseSession(u32),

    // Canale di una sessione.
    /// Chiede che cosa può usare un'applicazione che ha dichiarato queste risorse.
    Evaluate(Application<'a>, Resources),
    /// Registra la risposta dell'utente.
    Choose {
        application: Application<'a>,
        resource: Resource,
        is_allowed: bool,
        is_permanent: bool,
    },
    Forget(Application<'a>, Resource),
    /// Scelta alla posizione indicata.
    GetChoice(u32),
    /// Chiede un canale di amministrazione, che scade dopo [`ADMINISTRATION`]. Il biglietto lo rilascia il
    /// servizio di identità.
    Administer([u8; 16]),
    /// Chiede un canale che legge il firewall e può usare [`Self::Administer`], ma non vede i permessi. Serve alle
    /// impostazioni.
    ShareFirewall,

    // Anche il servizio di rete.
    /// Regola del firewall alla posizione indicata.
    GetRule(u32),
    /// Rete privata alla posizione indicata.
    GetNetwork(u32),
    /// Chiede un canale che riceve un messaggio vuoto a ogni modifica del firewall.
    Watch,
    /// Server cifrato dei nomi. [`Refusal::NotFound`] se non è stato scelto.
    GetNames,

    // Canale di amministrazione.
    /// Aggiunge una regola al firewall. Se non è permanente vale fino al prossimo avvio.
    AddRule {
        rule: Rule,
        is_permanent: bool,
    },
    RemoveRule(Rule),
    SetPlace(Router, Place),
    /// Sceglie il server cifrato dei nomi, o torna a quello indicato dalla rete.
    SetNames(Option<NameServer>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedChoice {
    pub choice: Choice,
    pub is_permanent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Done,
    /// Sessione aperta, con il suo canale.
    Session(u32),
    Evaluation(Evaluation),
    Choice(SavedChoice),
    /// Il nuovo canale arriva insieme.
    Administration,
    /// Il canale del firewall arriva insieme.
    Firewall,
    /// Regola, e se vale anche dopo il prossimo avvio.
    Rule(Rule, bool),
    Network(Router),
    Names(NameServer),
    /// Il canale dei segnali arriva insieme.
    Watching,
    Refused(Refusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    /// Richiesta non valida.
    Request,
    /// Il canale non dà questo diritto.
    Denied,
    /// Nome dell'applicazione non valido.
    Name,
    /// La risorsa non si può concedere a questo profilo.
    Forbidden,
    /// La scelta può valere solo per la sessione.
    SessionOnly,
    Limit,
    NotFound,
    /// Una regola blocca già lo stesso traffico.
    Covered,
    /// Il servizio di identità non risponde.
    Unavailable,
}

const REFUSALS: [Refusal; 9] = [
    Refusal::Request,
    Refusal::Denied,
    Refusal::Name,
    Refusal::Forbidden,
    Refusal::SessionOnly,
    Refusal::Limit,
    Refusal::NotFound,
    Refusal::Covered,
    Refusal::Unavailable,
];

impl From<firewall::Error> for Refusal {
    fn from(error: firewall::Error) -> Self {
        match error {
            firewall::Error::Covered => Self::Covered,
            firewall::Error::Limit => Self::Limit,
            firewall::Error::NotFound => Self::NotFound,
        }
    }
}

impl From<Error> for Refusal {
    fn from(error: Error) -> Self {
        match error {
            Error::Name => Self::Name,
            Error::Forbidden => Self::Forbidden,
            Error::SessionOnly => Self::SessionOnly,
            Error::Limit => Self::Limit,
            Error::NotFound => Self::NotFound,
        }
    }
}

type Buffer = [u8; MAX_LENGTH];

/// Scrive numeri e nome, in quest'ordine.
fn write(buffer: &mut Buffer, numbers: &[u32], name: &str) -> Option<usize> {
    let mut length = 0;
    let numbers = numbers.iter().flat_map(|number| number.to_le_bytes());
    for byte in numbers.chain(name.bytes()) {
        *buffer.get_mut(length)? = byte;
        length += 1;
    }
    Some(length)
}

fn write_bytes(buffer: &mut Buffer, bytes: &[u8]) -> Option<usize> {
    buffer.get_mut(..bytes.len())?.copy_from_slice(bytes);
    Some(bytes.len())
}

fn server(data: &[u8]) -> Option<NameServer> {
    NameServer::parse(str::from_utf8(data).ok()?)
}

fn rule(data: &[u8]) -> Option<Rule> {
    Rule::parse(str::from_utf8(data).ok()?)
}

/// Legge i numeri e restituisce ciò che segue.
fn read<const N: usize>(mut data: &[u8]) -> Option<([u32; N], &[u8])> {
    let mut numbers = [0; N];
    for number in &mut numbers {
        let (bytes, rest) = data.split_first_chunk()?;
        *number = u32::from_le_bytes(*bytes);
        data = rest;
    }
    Some((numbers, data))
}

/// Come [`read`], per un messaggio senza nome.
fn read_all<const N: usize>(data: &[u8]) -> Option<[u32; N]> {
    read(data)
        .filter(|(_, rest)| rest.is_empty())
        .map(|(numbers, _)| numbers)
}

fn profile(number: u32) -> Option<Profile> {
    Profile::from_byte(u8::try_from(number).ok()?)
}

fn resource(number: u32) -> Option<Resource> {
    Resource::from_byte(u8::try_from(number).ok()?)
}

fn flag(number: u32) -> Option<bool> {
    match number {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

impl<'a> Request<'a> {
    /// Scrive la richiesta e ne restituisce tipo e lunghezza, o `None` se il nome è troppo lungo.
    pub fn encode(&self, buffer: &mut Buffer) -> Option<(u32, usize)> {
        let (kind, length) = match self {
            Self::OpenSession(Owner::User(user)) => (1, write(buffer, &[0, *user], "")),
            Self::OpenSession(Owner::Guest) => (1, write(buffer, &[1, 0], "")),
            Self::CloseSession(session) => (2, write(buffer, &[*session], "")),
            Self::Evaluate(application, declared) => {
                let numbers = [application.profile as u32, declared.bits()];
                (10, write(buffer, &numbers, application.name))
            }
            Self::Choose {
                application,
                resource,
                is_allowed,
                is_permanent,
            } => {
                let numbers = [
                    application.profile as u32,
                    *resource as u32,
                    (*is_allowed).into(),
                    (*is_permanent).into(),
                ];
                (11, write(buffer, &numbers, application.name))
            }
            Self::Forget(application, resource) => {
                let numbers = [application.profile as u32, *resource as u32];
                (12, write(buffer, &numbers, application.name))
            }
            Self::GetChoice(index) => (13, write(buffer, &[*index], "")),
            Self::Administer(ticket) => (14, write_bytes(buffer, ticket)),
            Self::ShareFirewall => (15, Some(0)),
            Self::GetRule(index) => (20, write(buffer, &[*index], "")),
            Self::GetNetwork(index) => (21, write(buffer, &[*index], "")),
            Self::Watch => (22, Some(0)),
            Self::GetNames => (23, Some(0)),
            Self::AddRule { rule, is_permanent } => {
                let numbers = [(*is_permanent).into()];
                (30, write(buffer, &numbers, &rule.to_string()))
            }
            Self::RemoveRule(rule) => (31, write(buffer, &[], &rule.to_string())),
            Self::SetPlace(Router(address), place) => {
                let [a, b, c, d, e, f] = *address;
                let is_private = (*place == Place::Private).into();
                (32, write_bytes(buffer, &[is_private, a, b, c, d, e, f]))
            }
            Self::SetNames(server) => {
                let text = server.as_ref().map(NameServer::to_string);
                let numbers = [text.is_some().into()];
                (33, write(buffer, &numbers, &text.unwrap_or_default()))
            }
        };
        Some((kind, length?))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        let name = |data| {
            let name = str::from_utf8(data).ok()?;
            // Il servizio spiega perché un nome non va bene.
            Some(name)
        };
        Some(match kind {
            1 => Self::OpenSession(match read_all(data)? {
                [0, user] => Owner::User(user),
                [1, 0] => Owner::Guest,
                _ => return None,
            }),
            2 => {
                let [session] = read_all(data)?;
                Self::CloseSession(session)
            }
            10 => {
                let ([number, declared], rest) = read(data)?;
                let application = Application {
                    name: name(rest)?,
                    profile: profile(number)?,
                };
                Self::Evaluate(application, Resources::from_bits(declared)?)
            }
            11 => {
                let ([number, kind, is_allowed, is_permanent], rest) = read(data)?;
                Self::Choose {
                    application: Application {
                        name: name(rest)?,
                        profile: profile(number)?,
                    },
                    resource: resource(kind)?,
                    is_allowed: flag(is_allowed)?,
                    is_permanent: flag(is_permanent)?,
                }
            }
            12 => {
                let ([number, kind], rest) = read(data)?;
                let application = Application {
                    name: name(rest)?,
                    profile: profile(number)?,
                };
                Self::Forget(application, resource(kind)?)
            }
            13 => {
                let [index] = read_all(data)?;
                Self::GetChoice(index)
            }
            14 => Self::Administer(data.try_into().ok()?),
            15 if data.is_empty() => Self::ShareFirewall,
            20 => {
                let [index] = read_all(data)?;
                Self::GetRule(index)
            }
            21 => {
                let [index] = read_all(data)?;
                Self::GetNetwork(index)
            }
            22 if data.is_empty() => Self::Watch,
            23 if data.is_empty() => Self::GetNames,
            33 => {
                let ([is_chosen], rest) = read(data)?;
                if flag(is_chosen)? {
                    Self::SetNames(Some(server(rest)?))
                } else {
                    rest.is_empty().then_some(Self::SetNames(None))?
                }
            }
            30 => {
                let ([is_permanent], rest) = read(data)?;
                Self::AddRule {
                    rule: rule(rest)?,
                    is_permanent: flag(is_permanent)?,
                }
            }
            31 => Self::RemoveRule(rule(data)?),
            32 => {
                let [is_private, address @ ..]: [u8; 7] = data.try_into().ok()?;
                let place = if flag(is_private.into())? {
                    Place::Private
                } else {
                    Place::Public
                };
                Self::SetPlace(Router(address), place)
            }
            _ => return None,
        })
    }
}

impl Reply {
    /// Scrive la risposta e ne restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut Buffer) -> Option<(u32, usize)> {
        let (kind, length) = match self {
            Self::Done => (100, Some(0)),
            Self::Session(id) => (101, write(buffer, &[*id], "")),
            Self::Evaluation(evaluation) => {
                let Evaluation {
                    allowed,
                    ask,
                    denied,
                    session_only,
                } = evaluation;
                let sets = [allowed, ask, denied, session_only].map(|set| set.bits());
                (102, write(buffer, &sets, ""))
            }
            Self::Choice(SavedChoice {
                choice,
                is_permanent,
            }) => {
                let numbers = [
                    choice.profile as u32,
                    choice.resource as u32,
                    choice.is_allowed.into(),
                    (*is_permanent).into(),
                ];
                (103, write(buffer, &numbers, &choice.application))
            }
            Self::Administration => (105, Some(0)),
            Self::Rule(rule, is_permanent) => {
                let numbers = [(*is_permanent).into()];
                (106, write(buffer, &numbers, &rule.to_string()))
            }
            Self::Network(Router(address)) => (107, write_bytes(buffer, address)),
            Self::Watching => (108, Some(0)),
            Self::Firewall => (109, Some(0)),
            Self::Names(server) => (110, write(buffer, &[], &server.to_string())),
            Self::Refused(refusal) => (104, write(buffer, &[*refusal as u32], "")),
        };
        Some((kind, length?))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        Some(match kind {
            100 if data.is_empty() => Self::Done,
            101 => {
                let [id] = read_all(data)?;
                Self::Session(id)
            }
            102 => {
                let sets: [u32; 4] = read_all(data)?;
                let [Some(allowed), Some(ask), Some(denied), Some(session_only)] =
                    sets.map(Resources::from_bits)
                else {
                    return None;
                };
                Self::Evaluation(Evaluation {
                    allowed,
                    ask,
                    denied,
                    session_only,
                })
            }
            103 => {
                let ([number, kind, is_allowed, is_permanent], rest) = read(data)?;
                let application = str::from_utf8(rest).ok();
                Self::Choice(SavedChoice {
                    choice: Choice {
                        profile: profile(number)?,
                        application: String::from(application.filter(|name| is_valid_name(name))?),
                        resource: resource(kind)?,
                        is_allowed: flag(is_allowed)?,
                    },
                    is_permanent: flag(is_permanent)?,
                })
            }
            104 => {
                let [number] = read_all(data)?;
                Self::Refused(*REFUSALS.get(number as usize)?)
            }
            105 if data.is_empty() => Self::Administration,
            106 => {
                let ([is_permanent], rest) = read(data)?;
                Self::Rule(rule(rest)?, flag(is_permanent)?)
            }
            107 => Self::Network(Router(data.try_into().ok()?)),
            108 if data.is_empty() => Self::Watching,
            109 if data.is_empty() => Self::Firewall,
            110 => Self::Names(server(data)?),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use nova_supervision::MAX_NAME;

    use super::*;

    const RULE: &str = "standard/editor uscita * tcp 192.0.2.0/24 80-80";
    const SERVER: &str = "2001:db8::9 dns.esempio.it";

    const APPLICATION: Application<'_> = Application {
        name: "editor",
        profile: Profile::Standard,
    };

    #[test]
    fn requests_survive_the_trip() {
        let all: Resources = Resource::ALL.into_iter().collect();
        for request in [
            Request::OpenSession(Owner::User(u32::MAX)),
            Request::OpenSession(Owner::Guest),
            Request::CloseSession(3),
            Request::Evaluate(APPLICATION, all),
            Request::Choose {
                application: APPLICATION,
                resource: Resource::Camera,
                is_allowed: true,
                is_permanent: false,
            },
            Request::Forget(APPLICATION, Resource::Background),
            Request::GetChoice(9),
            Request::Administer([7; 16]),
            Request::ShareFirewall,
            Request::GetRule(1),
            Request::GetNetwork(2),
            Request::Watch,
            Request::GetNames,
            Request::SetNames(None),
            Request::SetNames(NameServer::parse(SERVER)),
            Request::AddRule {
                rule: Rule::parse(RULE).unwrap(),
                is_permanent: true,
            },
            Request::RemoveRule(Rule::parse(RULE).unwrap()),
            Request::SetPlace(Router([1, 2, 3, 4, 5, 6]), Place::Private),
            Request::SetPlace(Router([1, 2, 3, 4, 5, 6]), Place::Public),
        ] {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = request.encode(&mut buffer).unwrap();
            assert_eq!(Request::decode(kind, &buffer[..length]), Some(request));
            // Ogni messaggio troncato in un numero è un errore.
            for length in 0..length.min(4) {
                assert_eq!(Request::decode(kind, &buffer[..length]), None);
            }
        }
    }

    #[test]
    fn replies_survive_the_trip() {
        let evaluation = Evaluation {
            allowed: [Resource::Gpu].into_iter().collect(),
            ask: [Resource::Screen].into_iter().collect(),
            denied: [Resource::Devices].into_iter().collect(),
            session_only: [Resource::Screen].into_iter().collect(),
        };
        let choice = SavedChoice {
            choice: Choice {
                profile: Profile::Restricted,
                application: "a".repeat(MAX_NAME),
                resource: Resource::Network,
                is_allowed: true,
            },
            is_permanent: true,
        };
        let refusals = REFUSALS.into_iter().map(Reply::Refused);
        let replies = [
            Reply::Done,
            Reply::Session(7),
            Reply::Evaluation(evaluation),
            Reply::Choice(choice),
            Reply::Administration,
            Reply::Rule(Rule::parse(RULE).unwrap(), false),
            Reply::Network(Router([1, 2, 3, 4, 5, 6])),
            Reply::Watching,
            Reply::Firewall,
            Reply::Names(NameServer::parse(SERVER).unwrap()),
        ];
        for reply in replies.into_iter().chain(refusals) {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = reply.encode(&mut buffer).unwrap();
            assert_eq!(Reply::decode(kind, &buffer[..length]), Some(reply));
        }
    }

    #[test]
    fn invalid_messages_are_refused() {
        let bytes = |numbers: &[u32]| -> Vec<u8> {
            let numbers = numbers.iter();
            numbers.flat_map(|number| number.to_le_bytes()).collect()
        };
        for (kind, numbers) in [
            (0, &[][..]),
            (1, &[2, 0]),
            (1, &[1, 5]),
            (2, &[1, 1]),
            (10, &[3, 0]),
            (10, &[256, 0]),
            (10, &[0, 1 << 16]),
            (11, &[0, 16, 1, 1]),
            (11, &[0, 0, 2, 1]),
            (11, &[0, 0, 1, 2]),
            (12, &[0, u32::MAX]),
            (13, &[]),
            (14, &[0; 3]),
            (15, &[0]),
            (22, &[0]),
            (30, &[1]),
            (31, &[1]),
            (32, &[1]),
            (33, &[]),
            (33, &[1]),
            (33, &[2]),
            (33, &[0, 1]),
        ] {
            let data = bytes(numbers);
            assert_eq!(Request::decode(kind, &data), None, "{kind} {numbers:?}");
        }
        let mut long = [0; MAX_LENGTH];
        let name = "a".repeat(MAX_LENGTH);
        let application = Application {
            name: &name,
            profile: Profile::System,
        };
        let request = Request::Evaluate(application, Resources::default());
        assert_eq!(request.encode(&mut long), None);
        assert_eq!(Reply::decode(104, &bytes(&[9])), None);
        assert_eq!(Reply::decode(100, &[0]), None);
    }
}

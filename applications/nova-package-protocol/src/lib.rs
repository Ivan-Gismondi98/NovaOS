//! Protocollo del servizio dei pacchetti.
//!
//! Ogni canale dà un solo ruolo. Una sessione può soltanto leggere l'elenco delle applicazioni; per
//! modificarlo presenta il biglietto che il servizio di identità rilascia a un amministratore, e riceve un
//! altro canale. **Protocollo provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use core::time::Duration;

use nova_app_manifest::{Kind, Platform, Processor, Version};
use nova_package::{Author, MAX_HEAD, PublicKey};

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x504b_0001;
/// Nome del servizio.
pub const SERVICE: &str = "pacchetti";
/// Byte della memoria con cui arriva un pacchetto: contiene ogni intestazione.
pub const MEMORY: usize = 2 << 20;
const _: () = assert!(MAX_HEAD <= MEMORY);
/// Tempo per cominciare un'operazione con un canale di amministrazione. Quella in corso può concludersi.
pub const ADMINISTRATION: Duration = Duration::from_secs(5 * 60);
/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    // Chi avvia il sistema.
    /// Chiede un canale per una sessione.
    OpenSession,

    // Sessione.
    /// Applicazione alla posizione indicata, in ordine di identificativo.
    Get(u32),
    /// Chiede un canale di amministrazione, che vale per [`ADMINISTRATION`].
    Administer([u8; 16]),
    /// Chiede un altro canale della sessione, con gli stessi diritti, per un suo programma.
    Share,
    /// Copia i caratteri di questo pacchetto nella memoria consegnata, dopo averne controllato la firma. Chi la
    /// consegna decide quanta ne serve, e la presta agli altri. Dopo un rifiuto il contenuto non vale.
    ReadFont(&'a str),

    // Amministrazione.
    /// Chiede la memoria in cui scrivere un pacchetto. Ogni canale ne ha una, e alcuni pacchetti possono arrivare
    /// insieme. Se i posti sono finiti riceve [`Refusal::Busy`] finché un altro canale non si chiude.
    Attach,
    /// Comincia dall'intestazione, che occupa i primi byte della memoria.
    Begin(u32),
    /// Riceve la parte successiva del contenuto, all'inizio della memoria.
    Receive(u32),
    /// Installa ciò che è arrivato. La chiave è quella che l'utente ha accettato.
    Commit(PublicKey),
    /// Abbandona ciò che è arrivato.
    Cancel,
    Uninstall(&'a str),
}

/// Applicazione installata. Il resto si legge nella sua cartella.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Application {
    pub name: String,
    pub version: Version,
    pub kind: Kind,
    pub platform: Platform,
    /// Chi l'ha firmata. Manca se non viene da un pacchetto.
    pub key: Option<PublicKey>,
}

/// Rapporto tra un pacchetto e ciò che è installato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub author: Author,
    /// Versione che verrebbe sostituita.
    pub previous: Option<Version>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Done,
    /// Con un canale.
    Shared,
    /// Con la memoria.
    Memory,
    Application(Application),
    Proposal(Proposal),
    Refused(Refusal),
}

/// Motivo per cui una richiesta non ha avuto effetto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Il canale non dà questo diritto o è scaduto, oppure il biglietto non è valido.
    Denied,
    /// Richiesta non valida, o fuori posto.
    Request,
    /// Si stanno già installando troppe applicazioni insieme.
    Busy,
    /// Il pacchetto è alterato, incompleto o non si può interpretare.
    Package,
    /// Richiede almeno questa versione di NOVA OS.
    System(Version),
    /// I suoi programmi sono per quest'altro processore.
    Processor(Processor),
    /// Firma diversa da quella attesa.
    Publisher,
    /// È già installata questa versione, successiva.
    Older(Version),
    /// Manca questa applicazione, o la sua versione non è adatta.
    Missing(String),
    /// Questa applicazione ne ha bisogno.
    Needed(String),
    NotFound,
    /// Troppe applicazioni.
    Limit,
    /// Lo spazio sul disco non basta.
    Full,
    /// Un altro servizio non risponde, o la memoria è esaurita.
    Unavailable,
}

/// Scrive in ordine i campi di un messaggio.
struct Writer<'b> {
    buffer: &'b mut [u8],
    length: usize,
}

impl Writer<'_> {
    fn bytes(&mut self, data: &[u8]) -> Option<()> {
        let end = self.length + data.len();
        self.buffer.get_mut(self.length..end)?.copy_from_slice(data);
        self.length = end;
        Some(())
    }

    fn number(&mut self, number: u32) -> Option<()> {
        self.bytes(&number.to_le_bytes())
    }

    fn version(&mut self, version: Version) -> Option<()> {
        self.number(version.major)?;
        self.number(version.minor)?;
        self.number(version.patch)
    }

    fn option<T>(
        &mut self,
        value: Option<T>,
        write: impl FnOnce(&mut Self, T) -> Option<()>,
    ) -> Option<()> {
        self.bytes(&[u8::from(value.is_some())])?;
        value.map_or(Some(()), |value| write(self, value))
    }
}

/// Legge in ordine i campi di un messaggio.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (data, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*data)
    }

    fn number(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }

    fn flag(&mut self) -> Option<bool> {
        match self.bytes()? {
            [0] => Some(false),
            [1] => Some(true),
            _ => None,
        }
    }

    fn version(&mut self) -> Option<Version> {
        Some(Version {
            major: self.number()?,
            minor: self.number()?,
            patch: self.number()?,
        })
    }

    /// Tutto ciò che resta.
    fn text(&mut self) -> Option<&'a str> {
        str::from_utf8(core::mem::take(&mut self.0)).ok()
    }

    /// Il messaggio deve finire qui.
    fn end<T>(self, value: T) -> Option<T> {
        self.0.is_empty().then_some(value)
    }
}

impl<'a> Request<'a> {
    /// Scrive la richiesta e ne restituisce tipo e lunghezza, o `None` se un nome è troppo lungo.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> Option<(u32, usize)> {
        let mut writer = Writer { buffer, length: 0 };
        let kind = match self {
            Self::OpenSession => 1,
            Self::Get(index) => {
                writer.number(*index)?;
                10
            }
            Self::Administer(ticket) => {
                writer.bytes(ticket)?;
                11
            }
            Self::Share => 12,
            Self::ReadFont(name) => {
                writer.bytes(name.as_bytes())?;
                13
            }
            Self::Attach => 20,
            Self::Begin(length) => {
                writer.number(*length)?;
                21
            }
            Self::Receive(length) => {
                writer.number(*length)?;
                22
            }
            Self::Commit(key) => {
                writer.bytes(&key.0)?;
                23
            }
            Self::Cancel => 24,
            Self::Uninstall(name) => {
                writer.bytes(name.as_bytes())?;
                25
            }
        };
        Some((kind, writer.length))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let request = match kind {
            1 => Self::OpenSession,
            10 => Self::Get(reader.number()?),
            11 => Self::Administer(reader.bytes()?),
            12 => Self::Share,
            13 => Self::ReadFont(reader.text()?),
            20 => Self::Attach,
            21 => Self::Begin(reader.number()?),
            22 => Self::Receive(reader.number()?),
            23 => Self::Commit(PublicKey(reader.bytes()?)),
            24 => Self::Cancel,
            25 => Self::Uninstall(reader.text()?),
            _ => return None,
        };
        reader.end(request)
    }
}

impl Reply {
    /// Scrive la risposta all'inizio di `buffer` e ne restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8]) -> Option<(u32, usize)> {
        let mut writer = Writer { buffer, length: 0 };
        let kind = match self {
            Self::Done => 100,
            Self::Shared => 101,
            Self::Memory => 102,
            Self::Application(application) => {
                writer.version(application.version)?;
                writer.option(application.key, |writer, key| writer.bytes(&key.0))?;
                writer.bytes(&[
                    u8::from(application.platform == Platform::Linux),
                    match application.kind {
                        Kind::Application => 0,
                        Kind::Fonts => 1,
                        Kind::Model => 2,
                        Kind::Service => 3,
                    },
                ])?;
                writer.bytes(application.name.as_bytes())?;
                103
            }
            Self::Proposal(proposal) => {
                let author = match proposal.author {
                    Author::New => 0,
                    Author::Known => 1,
                    Author::Successor => 2,
                };
                writer.bytes(&[author])?;
                writer.option(proposal.previous, Writer::version)?;
                104
            }
            Self::Refused(refusal) => {
                refusal.encode(&mut writer)?;
                105
            }
        };
        Some((kind, writer.length))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let reply = match kind {
            100 => Self::Done,
            101 => Self::Shared,
            102 => Self::Memory,
            103 => {
                let version = reader.version()?;
                let key = if reader.flag()? {
                    Some(PublicKey(reader.bytes()?))
                } else {
                    None
                };
                let platform = if reader.flag()? {
                    Platform::Linux
                } else {
                    Platform::Nova
                };
                let kind = match reader.bytes()? {
                    [0] => Kind::Application,
                    [1] => Kind::Fonts,
                    [2] => Kind::Model,
                    [3] => Kind::Service,
                    _ => return None,
                };
                Self::Application(Application {
                    kind,
                    platform,
                    name: reader.text()?.into(),
                    version,
                    key,
                })
            }
            104 => {
                let author = match reader.bytes()? {
                    [0] => Author::New,
                    [1] => Author::Known,
                    [2] => Author::Successor,
                    _ => return None,
                };
                let previous = if reader.flag()? {
                    Some(reader.version()?)
                } else {
                    None
                };
                Self::Proposal(Proposal { author, previous })
            }
            105 => Self::Refused(Refusal::decode(&mut reader)?),
            _ => return None,
        };
        reader.end(reply)
    }
}

impl Refusal {
    fn encode(&self, writer: &mut Writer<'_>) -> Option<()> {
        let code = match self {
            Self::Denied => 0,
            Self::Request => 1,
            Self::Busy => 2,
            Self::Package => 3,
            Self::System(_) => 4,
            Self::Publisher => 5,
            Self::Older(_) => 6,
            Self::Missing(_) => 7,
            Self::Needed(_) => 8,
            Self::NotFound => 9,
            Self::Limit => 10,
            Self::Full => 11,
            Self::Unavailable => 12,
            Self::Processor(_) => 13,
        };
        writer.bytes(&[code])?;
        match self {
            Self::System(version) | Self::Older(version) => writer.version(*version),
            Self::Processor(processor) => writer.bytes(processor.name().as_bytes()),
            Self::Missing(name) | Self::Needed(name) => writer.bytes(name.as_bytes()),
            _ => Some(()),
        }
    }

    fn decode(reader: &mut Reader<'_>) -> Option<Self> {
        let [code] = reader.bytes()?;
        Some(match code {
            0 => Self::Denied,
            1 => Self::Request,
            2 => Self::Busy,
            3 => Self::Package,
            4 => Self::System(reader.version()?),
            5 => Self::Publisher,
            6 => Self::Older(reader.version()?),
            7 => Self::Missing(reader.text()?.into()),
            8 => Self::Needed(reader.text()?.into()),
            9 => Self::NotFound,
            10 => Self::Limit,
            11 => Self::Full,
            12 => Self::Unavailable,
            13 => Self::Processor(Processor::from_name(reader.text()?)?),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION: Version = Version {
        major: 1,
        minor: 20,
        patch: 300,
    };

    #[test]
    fn requests_survive_the_round_trip() {
        let requests = [
            Request::OpenSession,
            Request::Get(7),
            Request::Administer([5; 16]),
            Request::Share,
            Request::Attach,
            Request::Begin(1000),
            Request::Receive(MEMORY as u32),
            Request::Commit(PublicKey([9; 32])),
            Request::Cancel,
            Request::Uninstall("editor"),
            Request::ReadFont("caratteri"),
        ];
        for request in requests {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = request.encode(&mut buffer).unwrap();
            let decoded = Request::decode(kind, &buffer[..length]);
            assert_eq!(decoded.as_ref(), Some(&request));
            if !matches!(request, Request::Uninstall(_) | Request::ReadFont(_)) {
                assert_eq!(Request::decode(kind, &buffer[..length + 1]), None);
                if length > 0 {
                    assert_eq!(Request::decode(kind, &buffer[..length - 1]), None);
                }
            }
        }
        let long = "x".repeat(MAX_LENGTH + 1);
        assert_eq!(Request::Uninstall(&long).encode(&mut [0; MAX_LENGTH]), None);
        assert_eq!(Request::decode(25, b"\xff"), None);
        assert_eq!(Request::decode(99, b""), None);
    }

    #[test]
    fn replies_survive_the_round_trip() {
        let application = Application {
            name: "x".repeat(32),
            version: VERSION,
            kind: Kind::Application,
            platform: Platform::Linux,
            key: Some(PublicKey([3; 32])),
        };
        let unsigned = Application {
            key: None,
            kind: Kind::Fonts,
            platform: Platform::Nova,
            ..application.clone()
        };
        let model = Application {
            kind: Kind::Model,
            ..unsigned.clone()
        };
        let refusals = [
            Refusal::Denied,
            Refusal::Request,
            Refusal::Busy,
            Refusal::Package,
            Refusal::System(VERSION),
            Refusal::Processor(Processor::X86_64),
            Refusal::Processor(Processor::Arm64),
            Refusal::Publisher,
            Refusal::Older(VERSION),
            Refusal::Missing("motore".into()),
            Refusal::Needed("editor".into()),
            Refusal::NotFound,
            Refusal::Limit,
            Refusal::Full,
            Refusal::Unavailable,
        ];
        let replies = [
            Reply::Done,
            Reply::Shared,
            Reply::Memory,
            Reply::Application(application),
            Reply::Application(unsigned),
            Reply::Application(model),
            Reply::Proposal(Proposal {
                author: Author::New,
                previous: None,
            }),
            Reply::Proposal(Proposal {
                author: Author::Successor,
                previous: None,
            }),
            Reply::Proposal(Proposal {
                author: Author::Known,
                previous: Some(VERSION),
            }),
        ];
        for reply in replies.into_iter().chain(refusals.map(Reply::Refused)) {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = reply.encode(&mut buffer).unwrap();
            assert_eq!(Reply::decode(kind, &buffer[..length]), Some(reply));
        }
        assert_eq!(Reply::decode(104, &[3, 0]), None);
        assert_eq!(Reply::decode(105, &[13]), None);
        assert_eq!(Reply::decode(1, b""), None);
    }
}

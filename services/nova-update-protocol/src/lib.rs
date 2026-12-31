//! Protocollo del servizio che installa nuove versioni del sistema.
//!
//! Ogni canale dà un solo ruolo. Una sessione può soltanto leggere le versioni; per installarne una presenta
//! il biglietto che il servizio di identità rilascia a un amministratore, e riceve un altro canale.
//! **Protocollo provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_boot_slots::Version;
use nova_system_image::MAX_HEAD;

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5550_0001;
/// Nome del servizio.
pub const SERVICE: &str = "aggiornamenti";
/// Byte della memoria con cui arriva un'immagine: contiene ogni intestazione.
pub const MEMORY: usize = 1 << 20;
const _: () = assert!(MAX_HEAD <= MEMORY);
/// Tempo per cominciare un'installazione con un canale di amministrazione. Quella in corso può concludersi.
pub const ADMINISTRATION: Duration = Duration::from_secs(5 * 60);
/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    // Chi avvia il sistema.
    /// Chiede un canale per una sessione.
    OpenSession,

    // Sessione.
    GetVersions,
    /// Chiede un canale di amministrazione, che vale per [`ADMINISTRATION`].
    Administer([u8; 16]),
    /// Chiede un altro canale della sessione, con gli stessi diritti, per un suo programma.
    Share,

    // Amministrazione.
    /// Chiede la memoria in cui scrivere l'immagine. Finché il canale resta aperto, nessun altro può
    /// averla.
    Attach,
    /// Comincia dall'intestazione, che occupa i primi byte della memoria.
    Begin(u32),
    /// Riceve la parte successiva del contenuto, all'inizio della memoria.
    Receive(u32),
    /// Completa l'installazione: il prossimo avvio proverà la nuova versione.
    Commit,
    /// Abbandona ciò che è arrivato.
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Versions {
    /// Versione da usare quando nessuna è in prova.
    pub active: Version,
    /// Versione che il prossimo avvio proverà.
    pub ready: Option<Version>,
    /// Versione che non ha superato la prova.
    pub failed: Option<Version>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Done,
    /// Con un canale.
    Shared,
    /// Con la memoria.
    Memory,
    Versions(Versions),
    /// Versione dell'immagine.
    Version(Version),
    Refused(Refusal),
}

/// Motivo per cui una richiesta non ha avuto effetto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Il canale non dà questo diritto o è scaduto, oppure il biglietto non è valido.
    Denied,
    /// Richiesta non valida, o fuori posto.
    Request,
    /// Un altro amministratore sta installando una versione.
    Busy,
    /// L'immagine è alterata, incompleta o non si può interpretare.
    Image,
    /// Firma diversa da quella attesa.
    Signature,
    /// Non è successiva a questa, in uso.
    Older(Version),
    /// Non entra nel posto disponibile.
    Size,
    /// È per i computer con un altro processore.
    Processor,
    /// La versione in esecuzione è ancora in prova.
    Trial,
    /// Un altro servizio non risponde, o la memoria è esaurita.
    Unavailable,
}

/// Legge in ordine i campi di un messaggio.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (data, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*data)
    }

    fn number(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }

    fn version(&mut self) -> Option<Version> {
        Some([self.number()?, self.number()?, self.number()?])
    }

    /// Il messaggio deve finire qui.
    fn end<T>(self, value: T) -> Option<T> {
        self.0.is_empty().then_some(value)
    }
}

/// Scrive in ordine i campi di un messaggio, che entra sempre in [`MAX_LENGTH`] byte.
struct Writer<'b> {
    buffer: &'b mut [u8],
    length: usize,
}

impl Writer<'_> {
    fn bytes(&mut self, data: &[u8]) {
        self.buffer[self.length..self.length + data.len()].copy_from_slice(data);
        self.length += data.len();
    }

    fn version(&mut self, version: Version) {
        for number in version {
            self.bytes(&number.to_le_bytes());
        }
    }
}

impl Request {
    /// Scrive la richiesta e ne restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        let mut writer = Writer { buffer, length: 0 };
        let kind = match self {
            Self::OpenSession => 1,
            Self::GetVersions => 10,
            Self::Administer(ticket) => {
                writer.bytes(ticket);
                11
            }
            Self::Share => 12,
            Self::Attach => 20,
            Self::Begin(length) => {
                writer.bytes(&length.to_le_bytes());
                21
            }
            Self::Receive(length) => {
                writer.bytes(&length.to_le_bytes());
                22
            }
            Self::Commit => 23,
            Self::Cancel => 24,
        };
        (kind, writer.length)
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let request = match kind {
            1 => Self::OpenSession,
            10 => Self::GetVersions,
            11 => Self::Administer(reader.bytes()?),
            12 => Self::Share,
            20 => Self::Attach,
            21 => Self::Begin(reader.number()?),
            22 => Self::Receive(reader.number()?),
            23 => Self::Commit,
            24 => Self::Cancel,
            _ => return None,
        };
        reader.end(request)
    }
}

impl Reply {
    /// Scrive la risposta all'inizio di `buffer`, di almeno [`MAX_LENGTH`] byte, e ne restituisce tipo e
    /// lunghezza.
    pub fn encode(&self, buffer: &mut [u8]) -> (u32, usize) {
        let mut writer = Writer { buffer, length: 0 };
        let kind = match self {
            Self::Done => 100,
            Self::Shared => 101,
            Self::Memory => 102,
            Self::Versions(versions) => {
                writer.version(versions.active);
                // Il posto libero contiene una sola versione: pronta, fallita o nessuna.
                let (code, other) = match (versions.ready, versions.failed) {
                    (Some(version), _) => (1, version),
                    (None, Some(version)) => (2, version),
                    (None, None) => (0, [0; 3]),
                };
                writer.bytes(&[code]);
                writer.version(other);
                103
            }
            Self::Version(version) => {
                writer.version(*version);
                104
            }
            Self::Refused(refusal) => {
                refusal.encode(&mut writer);
                105
            }
        };
        (kind, writer.length)
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let reply = match kind {
            100 => Self::Done,
            101 => Self::Shared,
            102 => Self::Memory,
            103 => {
                let active = reader.version()?;
                let [code] = reader.bytes()?;
                let other = reader.version()?;
                Self::Versions(Versions {
                    active,
                    ready: (code == 1).then_some(other),
                    failed: (code == 2).then_some(other),
                })
            }
            104 => Self::Version(reader.version()?),
            105 => Self::Refused(Refusal::decode(&mut reader)?),
            _ => return None,
        };
        reader.end(reply)
    }
}

impl Refusal {
    fn encode(self, writer: &mut Writer<'_>) {
        let code = match self {
            Self::Denied => 0,
            Self::Request => 1,
            Self::Busy => 2,
            Self::Image => 3,
            Self::Signature => 4,
            Self::Older(_) => 5,
            Self::Size => 6,
            Self::Trial => 7,
            Self::Unavailable => 8,
            Self::Processor => 9,
        };
        writer.bytes(&[code]);
        if let Self::Older(version) = self {
            writer.version(version);
        }
    }

    fn decode(reader: &mut Reader<'_>) -> Option<Self> {
        let [code] = reader.bytes()?;
        Some(match code {
            0 => Self::Denied,
            1 => Self::Request,
            2 => Self::Busy,
            3 => Self::Image,
            4 => Self::Signature,
            5 => Self::Older(reader.version()?),
            6 => Self::Size,
            7 => Self::Trial,
            8 => Self::Unavailable,
            9 => Self::Processor,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION: Version = [1, 20, 300];

    #[test]
    fn requests_survive_the_round_trip() {
        for request in [
            Request::OpenSession,
            Request::GetVersions,
            Request::Administer([5; 16]),
            Request::Attach,
            Request::Begin(1000),
            Request::Receive(MEMORY as u32),
            Request::Commit,
            Request::Cancel,
        ] {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = request.encode(&mut buffer);
            assert_eq!(Request::decode(kind, &buffer[..length]), Some(request));
            assert_eq!(Request::decode(kind, &buffer[..length + 1]), None);
        }
        assert_eq!(Request::decode(11, &[0; 15]), None);
        assert_eq!(Request::decode(99, b""), None);
    }

    #[test]
    fn replies_survive_the_round_trip() {
        let versions = |ready, failed| {
            Reply::Versions(Versions {
                active: VERSION,
                ready,
                failed,
            })
        };
        let refusals = [
            Refusal::Denied,
            Refusal::Request,
            Refusal::Busy,
            Refusal::Image,
            Refusal::Signature,
            Refusal::Older(VERSION),
            Refusal::Size,
            Refusal::Processor,
            Refusal::Trial,
            Refusal::Unavailable,
        ];
        let replies = [
            Reply::Done,
            Reply::Shared,
            Reply::Memory,
            versions(None, None),
            versions(Some([2, 0, 0]), None),
            versions(None, Some([2, 0, 0])),
            Reply::Version(VERSION),
        ];
        for reply in replies.into_iter().chain(refusals.map(Reply::Refused)) {
            let mut buffer = [0; MAX_LENGTH];
            let (kind, length) = reply.encode(&mut buffer);
            assert_eq!(Reply::decode(kind, &buffer[..length]), Some(reply));
            assert_eq!(Reply::decode(kind, &buffer[..length + 1]), None);
        }
        assert_eq!(Reply::decode(105, &[10]), None);
    }
}

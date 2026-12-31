//! Protocollo del gestore delle applicazioni di una sessione.
//!
//! Lo usa la scrivania, che non riceve i canali dei permessi, dei segreti e della rete: può soltanto
//! chiedere di avviare un'applicazione installata, con ciò che l'utente le ha concesso, e usare i controlli rapidi.
//! **Protocollo provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod memory;

use alloc::string::String;
use core::fmt;

use nova_abi::Usage;
use nova_audio_protocol::Device;
use nova_net_protocol::Status;
use nova_permissions::{Evaluation, Resource, Resources};
use nova_sound::Direction;

pub use memory::{MemoryAlert, MemoryLevel};

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4150_0002;
/// Nome con cui la scrivania trova il gestore.
pub const SERVICE: &str = "applicazioni";
/// Nomi con cui un'applicazione con finestre trova i caratteri installati a parte. Ognuno è una memoria in sola lettura
/// con un file OpenType, seguito da zeri fino alla fine della pagina. I primi sono presenti, gli altri no.
pub const FONTS: [&str; 8] = [
    "caratteri-1",
    "caratteri-2",
    "caratteri-3",
    "caratteri-4",
    "caratteri-5",
    "caratteri-6",
    "caratteri-7",
    "caratteri-8",
];
/// Numero della scrivania. Quelli delle applicazioni partono da uno.
pub const DESKTOP: u32 = 0;
/// Byte di un messaggio, che può contenere il percorso di un file.
pub const MAX_LENGTH: usize = 1024;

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
    /// Apre un'immagine dei documenti, di cui si indica il percorso a partire da quella cartella. Risposta:
    /// [`Reply::Started`].
    ShowPicture(&'a str),
    /// Apre le impostazioni sulla pagina con questo nome, o ce le porta se sono già aperte. Risposta:
    /// [`Reply::Started`].
    OpenSettings(&'a str),
    /// Apre RustyFiles sul Cestino, o ce lo porta se è già aperto. Risposta: [`Reply::Started`].
    OpenTrash,
    /// Mostra in RustyFiles una cartella, o un documento scelto nella propria. Il percorso parte dai documenti.
    /// Risposta: [`Reply::Started`].
    ShowDocument(&'a str),
    /// Cerca un testo nei nomi dei documenti, in RustyFiles. Risposta: [`Reply::Started`].
    SearchDocuments(&'a str),
    /// Mostra in RustyFiles come si riordinerebbe la cartella che l'utente chiama così: decide lui, da lì. Risposta:
    /// [`Reply::Started`].
    TidyDocuments(Order, &'a str),
    /// Applicazione avviata alla posizione indicata, in ordine di avvio.
    GetRunning(u32),
    /// Ferma subito l'applicazione avviata con questo numero, che può perdere ciò che non ha salvato.
    Stop(u32),
    /// Chiede lo stato del computer. Risposta: [`Reply::Controls`].
    GetControls,
    /// Cambia il volume di tutto il computer. Risposta: [`Reply::Controls`], con quello che vale davvero.
    SetVolume(Volume),
    /// Chiede il dispositivo audio in questa posizione, da zero. Risposta: [`Reply::SoundDevice`].
    GetSoundDevice(u8),
    /// Sceglie il dispositivo con cui ascoltare o registrare, per tutto il computer, finché resta collegato. Con
    /// `nova_audio_protocol::AUTOMATIC` torna a scegliere il servizio.
    ChooseSoundDevice(Direction, u32),
    /// Porta tra i documenti ciò che le copie di sicurezza hanno finito di ripristinare.
    KeepRestored,
    /// Chiede se la sessione può sospendere il computer. Risposta: [`Reply::Done`], o un rifiuto.
    CanSuspend,
    /// Chiede di bloccare lo schermo e sospendere il computer. [`Reply::Done`] arriva prima che si sospenda.
    Suspend,
    /// Chiede se il firmware impone Secure Boot. Risposta: [`Reply::SecureBoot`].
    GetSecureBoot,
    /// Chiede se i dati del computer sono cifrati sul disco. Risposta: [`Reply::Encryption`].
    GetEncryption,
    /// Chiede gli indirizzi del computer, per mostrarli. Risposta: [`Reply::Network`].
    GetNetwork,
    /// Chiede le risorse in uso nell'intero computer. Risposta: [`Reply::Usage`].
    GetMachineUsage,
    /// Come sopra, per l'applicazione avviata con questo numero, o per la scrivania se è [`DESKTOP`].
    GetUsage(u32),
    /// Chiede quanta memoria resta alla sessione. Risposta: [`Reply::MemoryLevel`].
    GetMemoryLevel,
    /// Chiede alla scrivania di aprire un'applicazione come se l'utente l'avesse scelta nel dock. [`Reply::Done`] arriva
    /// quando lo sa, prima delle domande sui permessi.
    Open(&'a str),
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
    Controls(Controls),
    /// Niente dopo l'ultima, o se il servizio non risponde.
    SoundDevice(Option<Device>),
    /// Senza se manca la scheda, o se il suo servizio non risponde.
    Network(Option<Status>),
    Usage(Usage),
    /// Assente se non si sa.
    SecureBoot(Option<bool>),
    /// Assente se non si sa.
    Encryption(Option<bool>),
    MemoryLevel(MemoryLevel),
    Refused(Refusal),
}

/// Ciò che mostrano i controlli rapidi. Una parte assente manca al computer, o il suo servizio non risponde.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Controls {
    pub network: Option<Network>,
    pub volume: Option<Volume>,
    pub system: Option<System>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Network {
    /// Il cavo è scollegato.
    Unplugged,
    /// Il cavo è collegato, ma il computer non ha ancora un indirizzo.
    Waiting,
    Connected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    level: u8,
    pub is_muted: bool,
}

impl Volume {
    pub const MAX: u8 = 100;

    /// `None` se `level` supera [`Self::MAX`].
    #[must_use]
    pub fn new(level: u8, is_muted: bool) -> Option<Self> {
        (level <= Self::MAX).then_some(Self { level, is_muted })
    }

    #[must_use]
    pub fn level(self) -> u8 {
        self.level
    }
}

/// Versione di NOVA OS: maggiore, minore e correzione.
pub type Version = [u32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct System {
    pub version: Version,
    /// Versione che si userà dal prossimo avvio.
    pub ready: Option<Version>,
}

impl Controls {
    const LENGTH: usize = 1 + 2 + 1 + 24;

    fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[0] = self.network.map_or(0, |network| network as u8 + 1);
        [data[1], data[2]] = match self.volume {
            Some(volume) => [volume.level, 1 + u8::from(volume.is_muted)],
            None => [0, 0],
        };
        if let Some(System { version, ready }) = self.system {
            data[3] = 1 + u8::from(ready.is_some());
            let numbers = version.into_iter().chain(ready.unwrap_or_default());
            for (target, number) in data[4..].as_chunks_mut::<4>().0.iter_mut().zip(numbers) {
                *target = number.to_le_bytes();
            }
        }
        data
    }

    fn decode(data: &[u8]) -> Option<Self> {
        let data: &[u8; Self::LENGTH] = data.try_into().ok()?;
        let [network, level, sound, kind, numbers @ ..] = data;
        let numbers = numbers.as_chunks::<4>().0;
        let version = |first: usize| -> Option<Version> {
            let numbers = numbers.get(first..first + 3)?;
            let mut version = [0; 3];
            for (target, number) in version.iter_mut().zip(numbers) {
                *target = u32::from_le_bytes(*number);
            }
            Some(version)
        };
        Some(Self {
            network: match network {
                0 => None,
                1 => Some(Network::Unplugged),
                2 => Some(Network::Waiting),
                3 => Some(Network::Connected),
                _ => return None,
            },
            volume: match sound {
                0 => None,
                1 | 2 => Some(Volume::new(*level, *sound == 2)?),
                _ => return None,
            },
            system: match kind {
                0 => None,
                1 | 2 => Some(System {
                    version: version(0)?,
                    ready: if *kind == 2 { Some(version(3)?) } else { None },
                }),
                _ => return None,
            },
        })
    }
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
    /// Si è fermata per un proprio errore.
    Interrupted,
    /// L'ha fermata chi usa il computer, con [`Request::Stop`].
    Stopped,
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
    /// Un servizio non risponde.
    Unavailable,
    /// Le applicazioni aperte occupano quasi tutta la memoria.
    Memory,
    /// Contiene il motore delle pagine, a cui serve più memoria di quella libera.
    EngineMemory,
    /// È collegato un disco esterno, che va prima espulso.
    ExternalDisk,
}

const REFUSALS: [Refusal; 11] = [
    Refusal::Request,
    Refusal::NotFound,
    Refusal::Application,
    Refusal::Compatibility,
    Refusal::Signature,
    Refusal::Forbidden,
    Refusal::Limit,
    Refusal::Unavailable,
    Refusal::Memory,
    Refusal::EngineMemory,
    Refusal::ExternalDisk,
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
            Self::GetControls => (6, Some(0)),
            Self::SetVolume(volume) => {
                let data = [volume.level, volume.is_muted.into()];
                (7, write(buffer, &data, ""))
            }
            Self::GetNetwork => (8, Some(0)),
            Self::GetMachineUsage => (9, Some(0)),
            Self::GetSoundDevice(index) => (11, write(buffer, &[index], "")),
            Self::ChooseSoundDevice(direction, number) => {
                buffer[..4].copy_from_slice(&number.to_le_bytes());
                buffer[4..5].copy_from_slice(&direction.encode());
                (12, Some(5))
            }
            Self::KeepRestored => (13, Some(0)),
            Self::GetUsage(id) => (10, write(buffer, &id.to_le_bytes(), "")),
            Self::ShowPicture(path) => (14, write(buffer, &[], path)),
            Self::OpenSettings(page) => (15, write(buffer, &[], page)),
            Self::OpenTrash => (16, Some(0)),
            Self::ShowDocument(path) => (17, write(buffer, &[], path)),
            Self::SearchDocuments(text) => (18, write(buffer, &[], text)),
            Self::CanSuspend => (19, Some(0)),
            Self::Suspend => (20, Some(0)),
            Self::GetSecureBoot => (21, Some(0)),
            Self::GetEncryption => (24, Some(0)),
            Self::GetMemoryLevel => (22, Some(0)),
            Self::Open(name) => (23, write(buffer, &[], name)),
            Self::TidyDocuments(order, folder) => {
                let is_by_month = order == Order::Month;
                (24, write(buffer, &[is_by_month.into()], folder))
            }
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
            6 if data.is_empty() => Self::GetControls,
            7 => {
                let [level, is_muted] = data else {
                    return None;
                };
                Self::SetVolume(Volume::new(*level, flag(*is_muted)?)?)
            }
            8 if data.is_empty() => Self::GetNetwork,
            9 if data.is_empty() => Self::GetMachineUsage,
            10 => Self::GetUsage(number(data)?),
            11 => {
                let &[index] = data else {
                    return None;
                };
                Self::GetSoundDevice(index)
            }
            12 => {
                let (device, direction) = data.split_first_chunk::<4>()?;
                Self::ChooseSoundDevice(Direction::decode(direction)?, number(device)?)
            }
            13 if data.is_empty() => Self::KeepRestored,
            14 => Self::ShowPicture(str::from_utf8(data).ok()?),
            15 => Self::OpenSettings(str::from_utf8(data).ok()?),
            16 if data.is_empty() => Self::OpenTrash,
            17 => Self::ShowDocument(str::from_utf8(data).ok()?),
            18 => Self::SearchDocuments(str::from_utf8(data).ok()?),
            19 if data.is_empty() => Self::CanSuspend,
            20 if data.is_empty() => Self::Suspend,
            21 if data.is_empty() => Self::GetSecureBoot,
            24 if data.is_empty() => Self::GetEncryption,
            22 if data.is_empty() => Self::GetMemoryLevel,
            23 => Self::Open(str::from_utf8(data).ok()?),
            24 => {
                let (is_by_month, folder) = data.split_first()?;
                let order = if flag(*is_by_month)? {
                    Order::Month
                } else {
                    Order::Kind
                };
                Self::TidyDocuments(order, str::from_utf8(folder).ok()?)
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
            Self::Controls(controls) => (105, write(buffer, &controls.encode(), "")),
            Self::Network(Some(status)) => (106, write(buffer, &status.encode(), "")),
            Self::Network(None) => (106, Some(0)),
            Self::SoundDevice(Some(device)) => {
                (108, Some(device.encode(buffer.first_chunk_mut()?)))
            }
            Self::SoundDevice(None) => (108, Some(0)),
            Self::Usage(usage) => (107, write(buffer, &usage.encode(), "")),
            Self::SecureBoot(Some(is_active)) => (109, write(buffer, &[u8::from(*is_active)], "")),
            Self::SecureBoot(None) => (109, Some(0)),
            Self::Encryption(Some(is_on)) => (111, write(buffer, &[u8::from(*is_on)], "")),
            Self::Encryption(None) => (111, Some(0)),
            Self::MemoryLevel(level) => (110, write(buffer, &[*level as u8], "")),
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
            105 => Self::Controls(Controls::decode(data)?),
            106 if data.is_empty() => Self::Network(None),
            106 => Self::Network(Some(Status::decode(data)?)),
            108 if data.is_empty() => Self::SoundDevice(None),
            108 => Self::SoundDevice(Some(Device::decode(data)?)),
            111 if data.is_empty() => Self::Encryption(None),
            111 => {
                let [is_on] = data else {
                    return None;
                };
                Self::Encryption(Some(flag(*is_on)?))
            }
            109 if data.is_empty() => Self::SecureBoot(None),
            109 => {
                let [is_active] = data else {
                    return None;
                };
                Self::SecureBoot(Some(flag(*is_active)?))
            }
            107 => Self::Usage(Usage::decode(data.try_into().ok()?)),
            110 => {
                let [level] = data else {
                    return None;
                };
                Self::MemoryLevel(*MemoryLevel::ALL.get(usize::from(*level))?)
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
            Outcome::Stopped => (2, 0),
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
            [2] => Outcome::Stopped,
            _ => return None,
        };
        Some(Self {
            id: u32::from_le_bytes(*id),
            outcome,
        })
    }
}

/// Messaggio che il gestore invia alle impostazioni o a RustyFiles, se sono già aperti: la pagina da mostrare, scelta
/// dall'utente altrove. Quelle di RustyFiles sono [`FilesPage`]. Chi si apre per mostrarne una la riceve come argomento.
pub const SHOW_PAGE: u32 = 201;

/// Messaggio che il gestore invia alla scrivania quando un'applicazione chiede di aprirne un'altra: vedere [`Opening`].
pub const OPEN: u32 = 203;

/// Che cosa aprire, come se l'utente l'avesse scelto nella scrivania.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening<'a> {
    pub name: &'a str,
    /// Solo per le impostazioni e RustyFiles, come in [`SHOW_PAGE`].
    pub page: Option<&'a str>,
}

impl fmt::Display for Opening<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name)?;
        self.page
            .map_or(Ok(()), |page| write!(formatter, " {page}"))
    }
}

impl<'a> Opening<'a> {
    /// Un identificativo non contiene spazi.
    #[must_use]
    pub fn parse(text: &'a str) -> Self {
        match text.split_once(' ') {
            Some((name, page)) => Self {
                name,
                page: Some(page),
            },
            None => Self {
                name: text,
                page: None,
            },
        }
    }
}

/// Che cosa deve mostrare RustyFiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilesPage<'a> {
    Trash,
    /// Una cartella, o un documento nella propria. Il percorso parte dai documenti.
    Document(&'a str),
    /// Un testo cercato in tutti i documenti.
    Search(&'a str),
    /// La proposta di riordinare i file di una cartella, che l'utente può confermare. Il testo è il nome o il percorso
    /// come l'ha scritto lui; vuoto indica tutti i documenti.
    Tidy(Order, &'a str),
}

/// Come riordinare una cartella.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Immagini con immagini, testi con testi.
    Kind,
    /// Secondo il mese dell'ultima modifica.
    Month,
}

const KIND: &str = "tipo";
const MONTH: &str = "mese";

const TRASH: &str = "cestino";

impl fmt::Display for FilesPage<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Trash => formatter.write_str(TRASH),
            Self::Document(path) => write!(formatter, "mostra {path}"),
            Self::Search(text) => write!(formatter, "cerca {text}"),
            Self::Tidy(order, folder) => {
                let order = match order {
                    Order::Kind => KIND,
                    Order::Month => MONTH,
                };
                write!(formatter, "riordina {order} {folder}")
            }
        }
    }
}

impl<'a> FilesPage<'a> {
    #[must_use]
    pub fn parse(page: &'a str) -> Option<Self> {
        if page == TRASH {
            return Some(Self::Trash);
        }
        match page.split_once(' ')? {
            ("mostra", path) => Some(Self::Document(path)),
            ("cerca", text) => Some(Self::Search(text)),
            ("riordina", rest) => match rest.split_once(' ')? {
                (KIND, folder) => Some(Self::Tidy(Order::Kind, folder)),
                (MONTH, folder) => Some(Self::Tidy(Order::Month, folder)),
                _ => None,
            },
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;

    use nova_audio_protocol::Use;
    use nova_sound::Name;

    use super::*;

    #[test]
    fn pages_of_the_files_survive_the_round_trip() {
        for page in [
            FilesPage::Trash,
            FilesPage::Document("Viaggi/orari di Lisbona.txt"),
            FilesPage::Search("due parole"),
            FilesPage::Tidy(Order::Kind, "Viaggi/Lisbona 2026"),
            FilesPage::Tidy(Order::Month, ""),
        ] {
            assert_eq!(FilesPage::parse(&page.to_string()), Some(page));
        }
        assert_eq!(FilesPage::parse("altro testo"), None);
        assert_eq!(FilesPage::parse("cerca"), None);
        assert_eq!(FilesPage::parse("riordina tutto subito"), None);
    }

    #[test]
    fn an_opening_survives_the_round_trip() {
        for page in [None, Some("cerca due parole")] {
            let opening = Opening {
                name: "rustyfiles",
                page,
            };
            assert_eq!(Opening::parse(&opening.to_string()), opening);
        }
    }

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
            Request::GetControls,
            Request::SetVolume(Volume::new(35, true).unwrap()),
            Request::GetSoundDevice(2),
            Request::ChooseSoundDevice(Direction::Capture, 7),
            Request::KeepRestored,
            Request::GetNetwork,
            Request::GetMachineUsage,
            Request::GetMemoryLevel,
            Request::GetUsage(7),
            Request::ShowPicture("Viaggi/Città/foto 1.jpg"),
            Request::OpenSettings("copie"),
            Request::OpenTrash,
            Request::ShowDocument("Viaggi/orari di Lisbona.txt"),
            Request::SearchDocuments("due parole"),
            Request::TidyDocuments(Order::Kind, "Viaggi/Lisbona"),
            Request::TidyDocuments(Order::Month, ""),
            Request::CanSuspend,
            Request::Suspend,
            Request::GetSecureBoot,
            Request::GetEncryption,
            Request::Open("wordcraft"),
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
            (6, b"\x00"),
            (7, b"\x65\x00"),
            (7, b"\x01\x02"),
            (8, b"\x00"),
            (14, b"foto\xff"),
            (16, b"\x00"),
            (20, b"\x00"),
            (21, b"\x00"),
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
            Reply::Network(None),
            Reply::MemoryLevel(MemoryLevel::AlmostFull),
            Reply::Usage(Usage {
                processor: u64::MAX,
                pages: 1,
                limit: 2,
                processors: 3,
            }),
            Reply::Network(Some(Status {
                is_connected: true,
                address: Some(([10, 0, 2, 15].into(), 24)),
                router_card: Some([1; 6]),
                names: Default::default(),
                ..Status::default()
            })),
            Reply::Controls(Controls::default()),
            Reply::SoundDevice(None),
            Reply::SoundDevice(Some(Device {
                number: 3,
                playback: Use::Chosen,
                capture: Use::Absent,
                is_removable: true,
                name: Name::new("à".repeat(32).chars()),
            })),
            Reply::Controls(Controls {
                network: Some(Network::Waiting),
                volume: Volume::new(Volume::MAX, false),
                system: Some(System {
                    version: [0, 13, 7],
                    ready: Some([1, 0, u32::MAX]),
                }),
            }),
        ];
        for reply in replies.into_iter().chain(REFUSALS.map(Reply::Refused)) {
            // Con un byte in più, da rifiutare.
            let mut buffer = [0; MAX_LENGTH + 1];
            let (data, _) = buffer.split_first_chunk_mut().unwrap();
            let (kind, length) = reply.encode(data).unwrap();
            assert_eq!(Reply::decode(kind, &buffer[..length]), Some(reply.clone()));
            if !matches!(reply, Reply::Running { .. } | Reply::SoundDevice(Some(_))) {
                assert_eq!(Reply::decode(kind, &buffer[..length + 1]), None);
            }
        }
        assert_eq!(Reply::decode(104, &[REFUSALS.len() as u8]), None);
    }

    #[test]
    fn endings_survive_the_round_trip() {
        for outcome in [Outcome::Exited(-1), Outcome::Interrupted, Outcome::Stopped] {
            let ended = Ended { id: 7, outcome };
            assert_eq!(Ended::decode(Ended::KIND, &ended.encode()), Some(ended));
            assert_eq!(Ended::decode(100, &ended.encode()), None);
        }
        assert_eq!(Ended::decode(Ended::KIND, &[3; Ended::LENGTH]), None);
        assert_eq!(Ended::decode(Ended::KIND, &[0; 8]), None);
    }
}

//! Come le Impostazioni comandano le copie di sicurezza.
//!
//! Il programma delle copie ha il disco, la chiave e i file; le Impostazioni ricevono solo questo canale. Ogni richiesta
//! ha una risposta immediata: ciò che richiede tempo si segue con [`State`].

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod client;

use std::io;
use std::path::{Path, PathBuf};

#[cfg(target_os = "nova")]
pub use client::{Backups, Error};

/// Nome del canale.
pub const SERVICE: &str = "copie";
pub const PROTOCOL: u32 = u32::from_le_bytes(*b"COPI");
/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 1024;
/// Byte del percorso di un documento. Uno più lungo si ripristina con la cartella che lo contiene.
pub const MAX_PATH: usize = 900;
/// Byte del nome di un disco. Il resto si tralascia.
pub const MAX_NAME: usize = 64;
/// Byte del nome di una cartella ripristinata.
pub const MAX_FOLDER: usize = 40;

/// Dove si ripristina, nella cartella personale. Chi avvia le applicazioni porta tra i documenti ciò che è completo.
pub const RESTORED: &str = "ripristinati";
/// Lì dentro, un ripristino non ancora completo.
pub const PARTIAL: &str = ".parziale";

pub type DiskId = [u8; 16];
pub type CopyId = [u8; 12];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    GetState,
    /// Disco in questa posizione, da zero. Risposta: [`Reply::Disk`].
    GetDisk(u8),
    /// Copia in questa posizione, dalla più recente. Risposta: [`Reply::Copy`].
    GetCopy(u16),
    /// Crea l'archivio su un disco. La chiave di recupero si legge poi con [`Self::GetRecoveryKey`].
    Create(DiskId),
    /// Usa l'archivio che un disco contiene già, con la sua chiave di recupero.
    Adopt(DiskId, &'a str),
    /// Fa subito una copia.
    BackUp,
    /// Ripristina i documenti di una copia in una cartella nuova, con questo nome.
    Restore(CopyId, &'a str),
    /// Risposta: [`Reply::RecoveryKey`].
    GetRecoveryKey,
    /// L'utente ha scritto la chiave di recupero: nessuno la può più leggere.
    ForgetRecoveryKey,
    /// Legge l'elenco dei documenti di una copia. Finito, si sfogliano con [`Self::GetItem`].
    Browse(CopyId),
    /// Voce in questa posizione di una cartella dell'ultima copia letta. Il percorso parte dai documenti, che sono
    /// vuoto. Risposta: [`Reply::Item`].
    GetItem(CopyId, u16, &'a str),
    /// Ripristina una sola voce in una cartella nuova, con questo nome. Il percorso è come in [`Self::GetItem`].
    RestoreItem(CopyId, &'a str, &'a str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    State(State),
    /// `None` oltre l'ultimo.
    Disk(Option<Disk>),
    /// `None` oltre l'ultima.
    Copy(Option<Saved>),
    /// `None` se non ce n'è una da mostrare.
    RecoveryKey(Option<String>),
    /// `None` oltre l'ultima.
    Item(Option<Item>),
    /// L'operazione è cominciata, o è già finita.
    Accepted,
    /// Un'altra operazione è in corso.
    Busy,
    /// La richiesta non è valida.
    Refused,
}

/// A che punto è il programma.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub activity: Activity,
    /// Esito dell'ultima operazione finita.
    pub outcome: Option<Outcome>,
    /// L'utente ha scelto un disco, che può non essere collegato.
    pub has_archive: bool,
    /// Una chiave di recupero attende di essere mostrata.
    pub has_recovery_key: bool,
    /// Dischi collegati che non possono contenere le copie.
    pub unsuitable: u8,
    /// Cambia insieme a dischi, copie o esito.
    pub revision: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Idle,
    Preparing,
    Copying,
    Restoring,
    /// Legge l'elenco di una copia.
    Reading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// L'archivio è pronto.
    Ready,
    Copied {
        /// File e cartelle che non si sono potuti leggere.
        skipped: u32,
    },
    Restored {
        files: u32,
        /// File che la copia non contiene più per intero.
        damaged: u32,
    },
    /// L'elenco di una copia è pronto.
    Listed,
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Il disco è stato tolto, è pieno o non funziona.
    Disk,
    /// Un altro programma lo sta usando.
    Busy,
    /// Contiene già delle copie.
    NotEmpty,
    /// La chiave di recupero non è quella di queste copie.
    WrongKey,
    /// Le copie sono danneggiate.
    Damaged,
    /// I segreti dell'utente non si possono leggere o cambiare.
    Secrets,
}

/// Disco collegato che può contenere le copie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    pub id: DiskId,
    /// Può averlo scelto chiunque.
    pub name: String,
    pub bytes: u64,
    pub content: Content,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    /// Nessuna copia.
    Nothing,
    /// Le copie di chi usa il computer.
    Own,
    /// Copie che si aprono con un'altra chiave.
    Other,
    /// Non si è potuto leggere.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    pub id: CopyId,
    /// Secondi dal 1970.
    pub time: u64,
    pub files: u64,
    pub bytes: u64,
    /// File e cartelle che non si sono potuti leggere.
    pub skipped: u64,
}

/// File o cartella dentro a una copia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub kind: ItemKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Folder,
    File { bytes: u64 },
}

/// Una cartella ripristinata ha un nome semplice: diventa parte di un percorso.
#[must_use]
pub fn is_valid_folder(name: &str) -> bool {
    let is_valid = |letter: char| letter.is_ascii_alphanumeric() || " .-".contains(letter);
    !name.is_empty()
        && name.len() <= MAX_FOLDER
        && name.starts_with(|letter: char| letter.is_ascii_alphanumeric())
        && !name.ends_with([' ', '.'])
        && name.chars().all(is_valid)
}

/// Un percorso libero in `folder`, con questo nome o con un numero dopo.
pub fn free_name(folder: &Path, name: &str) -> io::Result<PathBuf> {
    let mut path = folder.join(name);
    let mut number = 2;
    while path.try_exists()? {
        path = folder.join(format!("{name} ({number})"));
        number += 1;
    }
    Ok(path)
}

/// Le prime lettere di un nome che stanno in [`MAX_NAME`] byte.
#[must_use]
pub fn shorten(name: &str) -> &str {
    &name[..name.floor_char_boundary(MAX_NAME)]
}

/// Scrive un messaggio, un campo dopo l'altro.
struct Writer<'a> {
    data: &'a mut [u8; MAX_LENGTH],
    length: usize,
}

impl Writer<'_> {
    fn put(&mut self, bytes: &[u8]) -> Option<()> {
        let end = self.length + bytes.len();
        self.data.get_mut(self.length..end)?.copy_from_slice(bytes);
        self.length = end;
        Some(())
    }
}

/// Toglie dall'inizio di un messaggio un campo di lunghezza fissa.
fn take<const N: usize>(data: &mut &[u8]) -> Option<[u8; N]> {
    let (field, rest) = data.split_first_chunk()?;
    *data = rest;
    Some(*field)
}

fn text(data: &[u8], most: usize) -> Option<&str> {
    str::from_utf8(data).ok().filter(|text| text.len() <= most)
}

impl<'a> Request<'a> {
    /// Tipo e lunghezza. `None` se un testo è troppo lungo.
    pub fn encode(&self, data: &mut [u8; MAX_LENGTH]) -> Option<(u32, usize)> {
        let mut writer = Writer { data, length: 0 };
        let kind = match self {
            Self::GetState => 1,
            Self::GetDisk(index) => {
                writer.put(&[*index])?;
                2
            }
            Self::GetCopy(index) => {
                writer.put(&index.to_le_bytes())?;
                3
            }
            Self::Create(disk) => {
                writer.put(disk)?;
                4
            }
            Self::Adopt(disk, key) => {
                writer.put(disk)?;
                writer.put(key.as_bytes())?;
                5
            }
            Self::BackUp => 6,
            Self::Restore(copy, folder) => {
                writer.put(copy)?;
                writer.put(folder.as_bytes())?;
                7
            }
            Self::GetRecoveryKey => 8,
            Self::ForgetRecoveryKey => 9,
            Self::Browse(copy) => {
                writer.put(copy)?;
                10
            }
            Self::GetItem(copy, index, folder) => {
                writer.put(copy)?;
                writer.put(&index.to_le_bytes())?;
                writer.put(folder.as_bytes())?;
                11
            }
            Self::RestoreItem(copy, folder, path) => {
                writer.put(copy)?;
                writer.put(&[folder.len().try_into().ok()?])?;
                writer.put(folder.as_bytes())?;
                writer.put(path.as_bytes())?;
                12
            }
        };
        Some((kind, writer.length))
    }

    #[must_use]
    pub fn decode(kind: u32, mut data: &'a [u8]) -> Option<Self> {
        let data = &mut data;
        let request = match kind {
            1 => Self::GetState,
            2 => Self::GetDisk(u8::from_le_bytes(take(data)?)),
            3 => Self::GetCopy(u16::from_le_bytes(take(data)?)),
            4 => Self::Create(take(data)?),
            5 => {
                let disk = take(data)?;
                return Some(Self::Adopt(disk, text(data, MAX_LENGTH)?));
            }
            6 => Self::BackUp,
            7 => {
                let copy = take(data)?;
                let folder = text(data, MAX_FOLDER).filter(|name| is_valid_folder(name))?;
                return Some(Self::Restore(copy, folder));
            }
            8 => Self::GetRecoveryKey,
            9 => Self::ForgetRecoveryKey,
            10 => Self::Browse(take(data)?),
            11 => {
                let (copy, index) = (take(data)?, u16::from_le_bytes(take(data)?));
                return Some(Self::GetItem(copy, index, text(data, MAX_PATH)?));
            }
            12 => {
                let (copy, [length]) = (take(data)?, take(data)?);
                let (folder, path) = data.split_at_checked(length.into())?;
                let folder = text(folder, MAX_FOLDER).filter(|name| is_valid_folder(name))?;
                let path = text(path, MAX_PATH).filter(|path| !path.is_empty())?;
                return Some(Self::RestoreItem(copy, folder, path));
            }
            _ => return None,
        };
        data.is_empty().then_some(request)
    }
}

const ACTIVITIES: [Activity; 5] = [
    Activity::Idle,
    Activity::Preparing,
    Activity::Copying,
    Activity::Restoring,
    Activity::Reading,
];
const FAILURES: [Failure; 6] = [
    Failure::Disk,
    Failure::Busy,
    Failure::NotEmpty,
    Failure::WrongKey,
    Failure::Damaged,
    Failure::Secrets,
];
const CONTENTS: [Content; 4] = [
    Content::Nothing,
    Content::Own,
    Content::Other,
    Content::Unknown,
];

fn flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

impl State {
    fn encode(&self, writer: &mut Writer<'_>) -> Option<()> {
        let (kind, first, second) = match self.outcome {
            None => (0, 0, 0),
            Some(Outcome::Ready) => (1, 0, 0),
            Some(Outcome::Copied { skipped }) => (2, skipped, 0),
            Some(Outcome::Restored { files, damaged }) => (3, files, damaged),
            Some(Outcome::Failed(failure)) => (4, failure as u32, 0),
            Some(Outcome::Listed) => (5, 0, 0),
        };
        writer.put(&[
            self.activity as u8,
            self.has_archive.into(),
            self.has_recovery_key.into(),
            self.unsuitable,
            kind,
        ])?;
        for number in [first, second, self.revision] {
            writer.put(&number.to_le_bytes())?;
        }
        Some(())
    }

    fn decode(data: &mut &[u8]) -> Option<Self> {
        let [activity, has_archive, has_recovery_key, unsuitable, kind] = take(data)?;
        let mut number = || Some(u32::from_le_bytes(take(data)?));
        let (first, second, revision) = (number()?, number()?, number()?);
        let outcome = match (kind, first, second) {
            (0, 0, 0) => None,
            (1, 0, 0) => Some(Outcome::Ready),
            (2, skipped, 0) => Some(Outcome::Copied { skipped }),
            (3, files, damaged) => Some(Outcome::Restored { files, damaged }),
            (4, failure, 0) => Some(Outcome::Failed(*FAILURES.get(failure as usize)?)),
            (5, 0, 0) => Some(Outcome::Listed),
            _ => return None,
        };
        Some(Self {
            activity: *ACTIVITIES.get(usize::from(activity))?,
            outcome,
            has_archive: flag(has_archive)?,
            has_recovery_key: flag(has_recovery_key)?,
            unsuitable,
            revision,
        })
    }
}

impl Reply {
    /// Tipo e lunghezza. `None` se un testo è troppo lungo.
    pub fn encode(&self, data: &mut [u8; MAX_LENGTH]) -> Option<(u32, usize)> {
        let mut writer = Writer { data, length: 0 };
        let kind = match self {
            Self::State(state) => {
                state.encode(&mut writer)?;
                101
            }
            Self::Disk(disk) => {
                if let Some(disk) = disk {
                    writer.put(&disk.id)?;
                    writer.put(&disk.bytes.to_le_bytes())?;
                    writer.put(&[disk.content as u8])?;
                    writer.put(shorten(&disk.name).as_bytes())?;
                }
                102
            }
            Self::Copy(copy) => {
                if let Some(copy) = copy {
                    writer.put(&copy.id)?;
                    for number in [copy.time, copy.files, copy.bytes, copy.skipped] {
                        writer.put(&number.to_le_bytes())?;
                    }
                }
                103
            }
            Self::RecoveryKey(key) => {
                writer.put(key.as_deref().unwrap_or_default().as_bytes())?;
                104
            }
            Self::Item(item) => {
                if let Some(item) = item {
                    let (kind, bytes) = match item.kind {
                        ItemKind::Folder => (0, 0),
                        ItemKind::File { bytes } => (1, bytes),
                    };
                    writer.put(&[kind])?;
                    writer.put(&bytes.to_le_bytes())?;
                    writer.put(item.name.as_bytes())?;
                }
                108
            }
            Self::Accepted => 105,
            Self::Busy => 106,
            Self::Refused => 107,
        };
        Some((kind, writer.length))
    }

    #[must_use]
    pub fn decode(kind: u32, mut data: &[u8]) -> Option<Self> {
        let data = &mut data;
        let reply = match kind {
            101 => Self::State(State::decode(data)?),
            102 | 103 | 108 if data.is_empty() => match kind {
                102 => Self::Disk(None),
                108 => Self::Item(None),
                _ => Self::Copy(None),
            },
            102 => {
                let (id, bytes, [content]) = (take(data)?, take(data)?, take(data)?);
                return Some(Self::Disk(Some(Disk {
                    id,
                    name: text(data, MAX_NAME)?.into(),
                    bytes: u64::from_le_bytes(bytes),
                    content: *CONTENTS.get(usize::from(content))?,
                })));
            }
            103 => {
                let id = take(data)?;
                let mut number = || Some(u64::from_le_bytes(take(data)?));
                Self::Copy(Some(Saved {
                    id,
                    time: number()?,
                    files: number()?,
                    bytes: number()?,
                    skipped: number()?,
                }))
            }
            104 => {
                let key = text(data, MAX_LENGTH)?;
                return Some(Self::RecoveryKey((!key.is_empty()).then(|| key.into())));
            }
            108 => {
                let ([kind], bytes) = (take(data)?, u64::from_le_bytes(take(data)?));
                let kind = match (kind, bytes) {
                    (0, 0) => ItemKind::Folder,
                    (1, bytes) => ItemKind::File { bytes },
                    _ => return None,
                };
                let name = text(data, MAX_LENGTH)?.into();
                return Some(Self::Item(Some(Item { name, kind })));
            }
            105 => Self::Accepted,
            106 => Self::Busy,
            107 => Self::Refused,
            _ => return None,
        };
        data.is_empty().then_some(reply)
    }
}

#[cfg(test)]
mod tests;

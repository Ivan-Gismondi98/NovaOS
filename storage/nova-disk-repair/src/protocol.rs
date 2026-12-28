//! Protocollo con cui una finestra chiede di esaminare e riparare un disco esterno.
//!
//! Ogni richiesta ha una risposta immediata: il lavoro continua da solo, e [`Request::State`] dice a che punto è. Si fa
//! un lavoro alla volta. **Il protocollo è provvisorio.**

pub use nova_ext4_check::Effect;
use nova_ext4_check::{Damage, Loss};
pub use nova_vfs::Kind;

pub const SERVICE: &str = "riparazione-dischi";
/// I 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4452_0001;
/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 1024;
/// Byte di un percorso in una risposta. Di uno più lungo arriva la fine.
pub const MAX_PATH: usize = MAX_LENGTH - 1;

/// Volume di un disco esterno, con il numero del suo collegamento.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub id: [u8; 16],
    pub connection: u32,
}

/// Dove copiare ciò che si recupera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    /// Una cartella nuova tra i documenti dell'utente.
    Documents,
    /// Una cartella nuova in un volume di un altro disco esterno.
    Volume(Target),
}

/// Quali percorsi di una perdita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PathList {
    /// I nomi del file.
    Own,
    /// I file con cui ha parti in comune.
    Shared,
}

/// Le richieste che avviano un lavoro hanno per risposta [`Reply::Done`], oppure [`Failure::Busy`] se ce n'è un altro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Prende un volume, che nessun altro può più usare, e lo esamina senza modificarlo. Se ne aveva già un altro lo
    /// lascia.
    Examine(Target),
    /// Risposta: [`Reply::State`].
    State,
    /// Una perdita dell'ultimo esame. Risposta: [`Reply::Loss`].
    Loss { examination: u32, index: u32 },
    /// Un percorso di una perdita. Risposta: [`Reply::Path`].
    Path {
        examination: u32,
        index: u32,
        list: PathList,
        place: u32,
    },
    /// Copia altrove tutto ciò che si legge.
    Rescue(Destination),
    /// Corregge ciò che si può senza perdere nulla, poi ripete l'esame.
    Repair,
    /// Prova in memoria a eliminare una perdita. Il risultato è in [`State::preview`].
    Preview { examination: u32, index: u32 },
    /// **Elimina** ciò che [`State::preview`] descrive, poi ripete l'esame. Va inviata solo dopo che l'utente ha visto e
    /// confermato. Il biglietto vale una volta sola.
    Eliminate { ticket: u32 },
    /// Allunga il volume, integro secondo l'ultimo esame, fino a `sectors` settori: vedere `ExternalDisks::room`. I file
    /// restano dove sono. Poi ripete l'esame. Il collegamento del volume cambia. Se resta [`Phase::Idle`] il volume non è
    /// più preso. Dopo un'interruzione si ripete con la stessa lunghezza, se serve dopo [`Self::Repair`].
    Extend { sectors: u64 },
    /// Interrompe un lavoro che legge soltanto. Quelli che scrivono sul disco danneggiato arrivano comunque in fondo.
    Stop,
    /// Lascia il volume, che si può di nuovo usare.
    Close,
    /// Nome del rapporto delle eliminazioni, tra i documenti. Risposta: [`Reply::Text`], vuota se non ce ne sono state.
    Report,
    /// Nome della cartella dell'ultimo recupero. Risposta: [`Reply::Text`].
    Folder,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    /// Nessun volume.
    #[default]
    Idle,
    /// Il volume è in attesa di una richiesta. [`State::failure`] riguarda l'ultimo lavoro.
    Ready,
    Examining,
    Rescuing,
    Repairing,
    Previewing,
    Eliminating,
    Extending,
}

/// Perché una richiesta o un lavoro non è riuscito.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Failure {
    /// Un altro lavoro è in corso, oppure qualcuno usa il volume.
    Busy = 1,
    /// Richiesta errata, o che in questo momento non ha senso.
    Request,
    /// Il disco è stato tolto o sostituito.
    Missing,
    /// Il disco non risponde o ha parti illeggibili: conviene copiare i dati prima di ogni altra cosa.
    Disk,
    /// Il volume non contiene un filesystem ext4 riconoscibile.
    Damaged,
    /// Il filesystem usa funzioni che la riparazione non conosce, oppure questa perdita non si può eliminare senza
    /// danneggiare altro.
    Unsupported,
    /// Il disco si può solo leggere.
    ReadOnly,
    /// L'esame non corrisponde più al disco: va ripetuto.
    Changed,
    /// Sul disco non c'è posto per conservare ciò che resta, o per descrivere un volume più lungo.
    Full,
    /// Il disco su cui si copia non si può usare.
    Destination,
    /// Il disco su cui si copia è lo stesso da riparare.
    SameDisk,
    /// Il rapporto non si può scrivere: senza, non si elimina nulla.
    Report,
    /// Interrotto da [`Request::Stop`].
    Stopped,
}

impl Failure {
    const ALL: [Self; 13] = [
        Self::Busy,
        Self::Request,
        Self::Missing,
        Self::Disk,
        Self::Damaged,
        Self::Unsupported,
        Self::ReadOnly,
        Self::Changed,
        Self::Full,
        Self::Destination,
        Self::SameDisk,
        Self::Report,
        Self::Stopped,
    ];

    fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|failure| *failure as u8 == byte)
    }
}

/// Se il volume contiene copie di sicurezza di NOVA OS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Backups {
    /// Le cartelle non si leggono abbastanza bene.
    #[default]
    Unknown,
    Absent,
    Present,
}

/// Eliminazione provata in memoria, da mostrare all'utente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preview {
    pub index: u32,
    /// Da indicare in [`Request::Eliminate`].
    pub ticket: u32,
    pub effect: Effect,
}

/// Risultato di un recupero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rescue {
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    /// File e cartelle elencati nel rapporto accanto ai file, perché non sono uguali agli originali.
    pub to_check: u64,
    /// Quelli non copiati perché non c'era più posto: con un altro disco si possono ancora recuperare.
    pub too_large: u64,
    /// Tutto è stato copiato, ed è uguale all'originale.
    pub is_whole: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub phase: Phase,
    /// Esito dell'ultimo lavoro, assente se è riuscito.
    pub failure: Option<Failure>,
    /// Cambia a ogni esame: le perdite di quello precedente non si possono più chiedere. Zero se non è riuscito.
    pub examination: u32,
    /// Problemi trovati, comprese le perdite.
    pub problems: u32,
    /// Perdite, ognuna da confermare.
    pub losses: u32,
    /// Ce ne sono altre, che si conosceranno dopo aver risolto queste.
    pub is_partial: bool,
    /// Prima di eliminare serve [`Request::Repair`], che completa le modifiche rimaste in sospeso.
    pub is_pending: bool,
    /// Il filesystem, senza problemi, è più corto del volume: un [`Request::Extend`] interrotto, per esempio, si completa
    /// ripetendolo con la lunghezza attuale.
    pub is_short: bool,
    pub backups: Backups,
    /// Eliminazioni riuscite da quando il volume è stato preso.
    pub eliminated: u32,
    /// Byte copiati dal recupero in corso.
    pub copied: u64,
    /// Ultimo recupero riuscito di questo volume.
    pub rescue: Option<Rescue>,
    pub preview: Option<Preview>,
}

/// Una perdita, senza i percorsi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Numero nel filesystem, zero per il registro delle modifiche.
    pub number: u32,
    pub kind: Option<Kind>,
    pub damage: Kept,
    /// Percorsi di [`PathList::Own`] e di [`PathList::Shared`].
    pub paths: [u32; 2],
}

/// Che cosa è danneggiato: vedere [`Damage`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    Content { size: Option<u64>, readable: u64 },
    Shared { size: u64 },
    Folder { names: u32 },
    Name,
    Attributes,
    Journal,
}

impl From<&Loss> for Entry {
    fn from(loss: &Loss) -> Self {
        let mut shared = 0;
        let damage = match &loss.damage {
            Damage::Content { size, readable } => Kept::Content {
                size: *size,
                readable: *readable,
            },
            Damage::Shared { size, with } => {
                shared = with.len() as u32;
                Kept::Shared { size: *size }
            }
            Damage::Folder { names } => Kept::Folder { names: *names },
            Damage::Name => Kept::Name,
            Damage::Attributes => Kept::Attributes,
            Damage::Journal => Kept::Journal,
        };
        Self {
            number: loss.number,
            kind: loss.kind,
            damage,
            paths: [loss.paths.len() as u32, shared],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Done,
    State(State),
    Loss(Entry),
    Path {
        /// Falso se manca l'inizio, perché una cartella superiore è persa o perché il percorso è troppo lungo.
        is_whole: bool,
        /// Può contenere qualunque byte: va adattato prima di mostrarlo.
        bytes: Vec<u8>,
    },
    Text(String),
    Failed(Failure),
}

impl Request {
    /// Tipo e dati del messaggio.
    #[must_use]
    pub fn encode(&self) -> (u32, Vec<u8>) {
        let mut writer = Writer::default();
        let kind = match *self {
            Self::Examine(target) => {
                writer.target(&target);
                1
            }
            Self::State => 2,
            Self::Loss { examination, index } => {
                writer.numbers([examination, index]);
                3
            }
            Self::Path {
                examination,
                index,
                list,
                place,
            } => {
                writer.numbers([examination, index, place]);
                writer.byte(list as u8);
                4
            }
            Self::Rescue(destination) => {
                if let Destination::Volume(target) = destination {
                    writer.target(&target);
                }
                5
            }
            Self::Repair => 6,
            Self::Preview { examination, index } => {
                writer.numbers([examination, index]);
                7
            }
            Self::Eliminate { ticket } => {
                writer.numbers([ticket]);
                8
            }
            Self::Stop => 9,
            Self::Close => 10,
            Self::Report => 11,
            Self::Folder => 12,
            Self::Extend { sectors } => {
                writer.u64(sectors);
                13
            }
        };
        (kind, writer.0)
    }

    /// `None` se il formato è errato.
    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let request = match kind {
            1 => Self::Examine(reader.target()?),
            2 => Self::State,
            3 => Self::Loss {
                examination: reader.u32()?,
                index: reader.u32()?,
            },
            4 => Self::Path {
                examination: reader.u32()?,
                index: reader.u32()?,
                place: reader.u32()?,
                list: match reader.byte()? {
                    0 => PathList::Own,
                    1 => PathList::Shared,
                    _ => return None,
                },
            },
            5 if data.is_empty() => Self::Rescue(Destination::Documents),
            5 => Self::Rescue(Destination::Volume(reader.target()?)),
            6 => Self::Repair,
            7 => Self::Preview {
                examination: reader.u32()?,
                index: reader.u32()?,
            },
            8 => Self::Eliminate {
                ticket: reader.u32()?,
            },
            9 => Self::Stop,
            10 => Self::Close,
            11 => Self::Report,
            12 => Self::Folder,
            13 => Self::Extend {
                sectors: reader.u64()?,
            },
            _ => return None,
        };
        reader.0.is_empty().then_some(request)
    }
}

impl Reply {
    /// Tipo e dati del messaggio, al massimo [`MAX_LENGTH`] byte.
    #[must_use]
    pub fn encode(&self) -> (u32, Vec<u8>) {
        let mut writer = Writer::default();
        let kind = match self {
            Self::Done => 1,
            Self::State(state) => {
                writer.state(state);
                2
            }
            Self::Loss(entry) => {
                writer.entry(entry);
                3
            }
            Self::Path { is_whole, bytes } => {
                let start = bytes.len().saturating_sub(MAX_PATH);
                writer.byte((*is_whole && start == 0).into());
                writer.0.extend_from_slice(&bytes[start..]);
                4
            }
            Self::Text(text) => {
                writer
                    .0
                    .extend_from_slice(&text.as_bytes()[..text.floor_char_boundary(MAX_LENGTH)]);
                5
            }
            Self::Failed(failure) => {
                writer.byte(*failure as u8);
                6
            }
        };
        (kind, writer.0)
    }

    /// `None` se il formato è errato.
    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let reply = match kind {
            1 => Self::Done,
            2 => Self::State(reader.state()?),
            3 => Self::Loss(reader.entry()?),
            4 => Self::Path {
                is_whole: reader.flag()?,
                bytes: core::mem::take(&mut reader.0).to_vec(),
            },
            5 => Self::Text(String::from_utf8(core::mem::take(&mut reader.0).to_vec()).ok()?),
            6 => Self::Failed(Failure::from_byte(reader.byte()?)?),
            _ => return None,
        };
        reader.0.is_empty().then_some(reply)
    }
}

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn byte(&mut self, value: u8) {
        self.0.push(value);
    }

    fn numbers<const N: usize>(&mut self, values: [u32; N]) {
        self.0.extend(values.into_iter().flat_map(u32::to_le_bytes));
    }

    fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn target(&mut self, target: &Target) {
        self.0.extend_from_slice(&target.id);
        self.numbers([target.connection]);
    }

    /// Un byte dice se il valore c'è.
    fn option<T>(&mut self, value: Option<T>, write: impl FnOnce(&mut Self, T)) {
        self.byte(value.is_some().into());
        if let Some(value) = value {
            write(self, value);
        }
    }

    fn state(&mut self, state: &State) {
        self.byte(state.phase as u8);
        self.option(state.failure, |writer, failure| writer.byte(failure as u8));
        self.numbers([
            state.examination,
            state.problems,
            state.losses,
            state.eliminated,
        ]);
        self.byte(state.is_partial.into());
        self.byte(state.is_pending.into());
        self.byte(state.is_short.into());
        self.byte(state.backups as u8);
        self.u64(state.copied);
        self.option(state.rescue, |writer, rescue| {
            for value in [
                rescue.files,
                rescue.folders,
                rescue.bytes,
                rescue.to_check,
                rescue.too_large,
            ] {
                writer.u64(value);
            }
            writer.byte(rescue.is_whole.into());
        });
        self.option(state.preview, |writer, preview| {
            writer.numbers([preview.index, preview.ticket]);
            writer.effect(&preview.effect);
        });
    }

    fn effect(&mut self, effect: &Effect) {
        match *effect {
            Effect::Kept { size, readable } => {
                self.byte(0);
                self.u64(size);
                self.u64(readable);
            }
            Effect::Separated => self.byte(1),
            Effect::Folder { names } => {
                self.byte(2);
                self.numbers([names]);
            }
            Effect::Moved => self.byte(3),
            Effect::Removed => self.byte(4),
            Effect::Name => self.byte(5),
            Effect::Attributes { is_part_kept } => {
                self.byte(6);
                self.byte(is_part_kept.into());
            }
            Effect::Journal => self.byte(7),
        }
    }

    fn entry(&mut self, entry: &Entry) {
        self.numbers([entry.number, entry.paths[0], entry.paths[1]]);
        self.byte(match entry.kind {
            None => 0,
            Some(Kind::File) => 1,
            Some(Kind::Directory) => 2,
            Some(Kind::Other) => 3,
        });
        match entry.damage {
            Kept::Content { size, readable } => {
                self.byte(0);
                self.u64(readable);
                self.option(size, Self::u64);
            }
            Kept::Shared { size } => {
                self.byte(1);
                self.u64(size);
            }
            Kept::Folder { names } => {
                self.byte(2);
                self.numbers([names]);
            }
            Kept::Name => self.byte(3),
            Kept::Attributes => self.byte(4),
            Kept::Journal => self.byte(5),
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (bytes, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*bytes)
    }

    fn byte(&mut self) -> Option<u8> {
        self.bytes().map(|[byte]| byte)
    }

    fn flag(&mut self) -> Option<bool> {
        match self.byte()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn u32(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.bytes().map(u64::from_le_bytes)
    }

    fn target(&mut self) -> Option<Target> {
        Some(Target {
            id: self.bytes()?,
            connection: self.u32()?,
        })
    }

    fn option<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<Option<T>> {
        if self.flag()? {
            read(self).map(Some)
        } else {
            Some(None)
        }
    }

    fn state(&mut self) -> Option<State> {
        let phase = match self.byte()? {
            0 => Phase::Idle,
            1 => Phase::Ready,
            2 => Phase::Examining,
            3 => Phase::Rescuing,
            4 => Phase::Repairing,
            5 => Phase::Previewing,
            6 => Phase::Eliminating,
            7 => Phase::Extending,
            _ => return None,
        };
        Some(State {
            phase,
            failure: self.option(|reader| Failure::from_byte(reader.byte()?))?,
            examination: self.u32()?,
            problems: self.u32()?,
            losses: self.u32()?,
            eliminated: self.u32()?,
            is_partial: self.flag()?,
            is_pending: self.flag()?,
            is_short: self.flag()?,
            backups: match self.byte()? {
                0 => Backups::Unknown,
                1 => Backups::Absent,
                2 => Backups::Present,
                _ => return None,
            },
            copied: self.u64()?,
            rescue: self.option(|reader| {
                Some(Rescue {
                    files: reader.u64()?,
                    folders: reader.u64()?,
                    bytes: reader.u64()?,
                    to_check: reader.u64()?,
                    too_large: reader.u64()?,
                    is_whole: reader.flag()?,
                })
            })?,
            preview: self.option(|reader| {
                Some(Preview {
                    index: reader.u32()?,
                    ticket: reader.u32()?,
                    effect: reader.effect()?,
                })
            })?,
        })
    }

    fn effect(&mut self) -> Option<Effect> {
        Some(match self.byte()? {
            0 => Effect::Kept {
                size: self.u64()?,
                readable: self.u64()?,
            },
            1 => Effect::Separated,
            2 => Effect::Folder { names: self.u32()? },
            3 => Effect::Moved,
            4 => Effect::Removed,
            5 => Effect::Name,
            6 => Effect::Attributes {
                is_part_kept: self.flag()?,
            },
            7 => Effect::Journal,
            _ => return None,
        })
    }

    fn entry(&mut self) -> Option<Entry> {
        let [number, own, shared] = [self.u32()?, self.u32()?, self.u32()?];
        Some(Entry {
            number,
            paths: [own, shared],
            kind: match self.byte()? {
                0 => None,
                1 => Some(Kind::File),
                2 => Some(Kind::Directory),
                3 => Some(Kind::Other),
                _ => return None,
            },
            damage: match self.byte()? {
                0 => Kept::Content {
                    readable: self.u64()?,
                    size: self.option(Self::u64)?,
                },
                1 => Kept::Shared { size: self.u64()? },
                2 => Kept::Folder { names: self.u32()? },
                3 => Kept::Name,
                4 => Kept::Attributes,
                5 => Kept::Journal,
                _ => return None,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: Target = Target {
        id: [7; 16],
        connection: 9,
    };

    #[test]
    fn requests_survive_the_conversion() {
        for request in [
            Request::Examine(TARGET),
            Request::State,
            Request::Loss {
                examination: 1,
                index: 2,
            },
            Request::Path {
                examination: 1,
                index: 2,
                list: PathList::Shared,
                place: 3,
            },
            Request::Rescue(Destination::Documents),
            Request::Rescue(Destination::Volume(TARGET)),
            Request::Repair,
            Request::Preview {
                examination: 1,
                index: 2,
            },
            Request::Eliminate { ticket: 5 },
            Request::Extend { sectors: 1 << 40 },
            Request::Stop,
            Request::Close,
            Request::Report,
            Request::Folder,
        ] {
            let (kind, mut data) = request.encode();
            assert_eq!(Request::decode(kind, &data), Some(request));
            data.push(0);
            assert_eq!(Request::decode(kind, &data), None);
        }
        assert_eq!(Request::decode(0, &[]), None);
        assert_eq!(Request::decode(8, &[1, 2, 3]), None);
    }

    #[test]
    fn replies_survive_the_conversion() {
        let effects = [
            Effect::Kept {
                size: 5,
                readable: 3,
            },
            Effect::Separated,
            Effect::Folder { names: 4 },
            Effect::Moved,
            Effect::Removed,
            Effect::Name,
            Effect::Attributes { is_part_kept: true },
            Effect::Journal,
        ];
        let mut replies = vec![
            Reply::Done,
            Reply::State(State::default()),
            Reply::Text("Riparazione 1.txt".into()),
            Reply::Path {
                is_whole: true,
                bytes: b"uno/\xff".to_vec(),
            },
        ];
        replies.extend(Failure::ALL.map(Reply::Failed));
        replies.extend(effects.map(|effect| {
            Reply::State(State {
                phase: Phase::Ready,
                failure: Some(Failure::Changed),
                examination: 1,
                problems: 2,
                losses: 3,
                is_partial: true,
                is_pending: true,
                is_short: true,
                backups: Backups::Present,
                eliminated: 4,
                copied: 5,
                rescue: Some(Rescue {
                    files: 6,
                    folders: 7,
                    bytes: 8,
                    to_check: 9,
                    too_large: 10,
                    is_whole: true,
                }),
                preview: Some(Preview {
                    index: 10,
                    ticket: 11,
                    effect,
                }),
            })
        }));
        for damage in [
            Kept::Content {
                size: Some(1),
                readable: 2,
            },
            Kept::Content {
                size: None,
                readable: 2,
            },
            Kept::Shared { size: 3 },
            Kept::Folder { names: 4 },
            Kept::Name,
            Kept::Attributes,
            Kept::Journal,
        ] {
            replies.push(Reply::Loss(Entry {
                number: 12,
                kind: Some(Kind::Directory),
                damage,
                paths: [1, 2],
            }));
        }
        for reply in replies {
            let (kind, data) = reply.encode();
            assert!(data.len() <= MAX_LENGTH);
            assert_eq!(Reply::decode(kind, &data), Some(reply));
        }
    }

    #[test]
    fn long_paths_keep_their_end() {
        let mut bytes = vec![b'a'; 3000];
        bytes.extend_from_slice(b"/fine");
        let whole = Reply::Path {
            is_whole: true,
            bytes: bytes.clone(),
        };
        let (kind, data) = whole.encode();
        assert_eq!(data.len(), MAX_LENGTH);
        let expected = Reply::Path {
            is_whole: false,
            bytes: bytes[bytes.len() - MAX_PATH..].to_vec(),
        };
        assert_eq!(Reply::decode(kind, &data), Some(expected));
    }
}

//! Protocollo tra i programmi e il servizio dei file.
//!
//! Un canale dà accesso a **una sola cartella** e a ciò che contiene, con i diritti decisi da chi lo
//! ha consegnato. I percorsi partono da lì e non possono uscirne: `..` non è un nome valido. Chi
//! possiede un canale ne può chiedere altri, per cartelle interne e con diritti uguali o minori.
//!
//! I contenuti dei file passano da una memoria condivisa, consegnata con [`Request::Attach`].

#![no_std]
#![forbid(unsafe_code)]

mod wire;

use nova_vfs::{Error as FileError, Info, Kind, Position, Space};
use wire::{Reader, Writer};

/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x464c_0001;
/// Spazio per ogni richiesta e ogni risposta.
pub const MAX_LENGTH: usize = 1024;
/// Lunghezza massima di un percorso; lo spostamento ne trasporta due che, insieme, la rispettano.
pub const MAX_PATH: usize = 960;

/// Messaggi tra il servizio e chi lo avvia.
pub mod owner {
    pub const PROTOCOL: u32 = 0x464f_0001;
    /// Inizia a usare un filesystem. Handle: un canale verso la sua partizione, che il servizio usa
    /// per intero. Dati: nessuno, oppure `nova_sealed_volume::Seal::encode`: allora il volume è in sola lettura, e ciò che
    /// non corrisponde alle impronte non si può leggere.
    ///
    /// Può seguire una memoria condivisa di `nova_file_server::saved::length` byte, che chi avvia il servizio conserva: il
    /// servizio vi annota i propri client. Se un altro si è interrotto segue anche ciò che ha inviato con [`CLIENTS`], e i
    /// suoi client si ritrovano dov'erano.
    pub const MOUNT: u32 = 1;
    /// Risposta a [`MOUNT`]. Dati: uno se il filesystem è in sola lettura, zero altrimenti.
    pub const READY: u32 = 2;
    /// Risposta a [`MOUNT`]: il filesystem non si può usare e il servizio termina. Dati:
    /// [`super::Error::to_byte`].
    pub const FAILED: u32 = 3;
    /// Aggiunge un client. Dati: [`super::Access`] su un byte e percorso della sua cartella. Handle:
    /// il canale. Se la cartella non esiste il canale viene chiuso.
    pub const CLIENT: u32 = 4;
    /// Al posto di [`MOUNT`]: cancella un disco e vi crea un volume vuoto. Dati: il formato su un byte, i 36 byte
    /// imprevedibili di `nova_disk_format::prepare` e il nome del volume, che può mancare. Handle: un canale verso il disco intero. Il servizio termina
    /// appena ha finito, dopo aver risposto [`READY`] o [`FAILED`].
    pub const PREPARE: u32 = 5;
    /// Come [`PREPARE`], ma il canale raggiunge una sola partizione, che diventa il volume: la tabella non si vede.
    pub const FORMAT: u32 = 6;

    /// Ultimo messaggio di un servizio che si interrompe: i suoi client, per quello che lo sostituirà. Handle: un canale.
    /// Contiene altri canali, e ognuno di questi i client, come li scrive e li legge `nova-storage`.
    pub const CLIENTS: u32 = 7;

    /// Al posto di [`MOUNT`]: apre un volume cifrato, e poi ne serve il contenuto con il protocollo `nova_block`, come
    /// farebbe il driver di un disco. Handle: un canale verso la partizione. Dati: i KiB che il calcolo può occupare, su 4
    /// byte, e la frase, al massimo [`MAX_SECRET`] byte. Risposta: [`READY`] senza dati, oppure [`FAILED`] con un
    /// [`Locked`]. I [`CLIENT`] non hanno dati: il loro canale raggiunge tutto il contenuto.
    ///
    /// Se i KiB sono zero non c'è nulla da calcolare: al posto della frase c'è la chiave dei dati, ottenuta con [`DERIVE`].
    pub const UNLOCK: u32 = 8;
    /// Dopo [`UNLOCK`], se il disco era sparito: un canale nuovo verso la stessa partizione.
    pub const DISK: u32 = 9;
    /// Come [`UNLOCK`], ma il servizio termina dopo aver risposto [`READY`] con la chiave dei dati. Provare una frase occupa
    /// molta memoria: così la occupa un processo che dura pochi istanti, e non quello che poi serve i dati.
    pub const DERIVE: u32 = 10;
    /// Come [`DERIVE`], dopo aver cambiato la frase del volume. Dati: i KiB, i byte della frase o della chiave di recupero
    /// attuale, su uno, e poi quella e la frase nuova, insieme al massimo [`MAX_SECRET`] byte. La chiave di recupero resta
    /// valida, la frase di prima no. Se il computer si spegne a metà, vale ancora la frase di prima o già quella nuova.
    pub const CHANGE: u32 = 11;
    pub const MAX_SECRET: usize = 512;

    /// Perché un volume cifrato non si apre.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u8)]
    pub enum Locked {
        /// La frase non è una di quelle del volume.
        Secret = 1,
        /// Le chiavi sul disco sono rovinate.
        Damaged,
        /// Non è un volume cifrato, o lo è in un modo sconosciuto.
        Unsupported,
        /// La frase richiede più memoria di quella concessa.
        Memory,
        /// Il disco non risponde, o il servizio si è interrotto.
        Device,
    }

    impl Locked {
        #[must_use]
        pub fn from_byte(byte: u8) -> Option<Self> {
            [
                Self::Secret,
                Self::Damaged,
                Self::Unsupported,
                Self::Memory,
                Self::Device,
            ]
            .into_iter()
            .find(|reason| *reason as u8 == byte)
        }
    }

    /// Codice di uscita di un servizio che non ha potuto rendere permanenti tutte le modifiche.
    pub const LOST_CHANGES: u32 = 3;
}

/// Che cosa si può fare in una cartella.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    pub read: bool,
    pub write: bool,
}

impl Access {
    pub const ALL: Self = Self {
        read: true,
        write: true,
    };
    pub const READ: Self = Self {
        read: true,
        write: false,
    };

    #[must_use]
    pub fn contains(self, other: Self) -> bool {
        (self.read || !other.read) && (self.write || !other.write)
    }

    #[must_use]
    pub fn to_byte(self) -> u8 {
        u8::from(self.read) | u8::from(self.write) << 1
    }

    #[must_use]
    pub fn from_byte(byte: u8) -> Option<Self> {
        (byte <= 3).then_some(Self {
            read: byte & 1 != 0,
            write: byte & 2 != 0,
        })
    }
}

/// Come aprire un file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub access: Access,
    /// Se il file non esiste lo crea.
    pub create: bool,
    /// Lo crea, e fallisce se esiste già.
    pub create_new: bool,
    /// Elimina il contenuto precedente.
    pub truncate: bool,
    /// Ogni scrittura finisce in fondo al file, ovunque indichi.
    pub append: bool,
}

impl Options {
    pub const READ: Self = Self {
        access: Access::READ,
        create: false,
        create_new: false,
        truncate: false,
        append: false,
    };

    fn to_byte(self) -> u8 {
        self.access.to_byte()
            | u8::from(self.create) << 2
            | u8::from(self.create_new) << 3
            | u8::from(self.truncate) << 4
            | u8::from(self.append) << 5
    }

    fn from_byte(byte: u8) -> Option<Self> {
        (byte < 1 << 6).then_some(Self {
            access: Access::from_byte(byte & 3)?,
            create: byte & 1 << 2 != 0,
            create_new: byte & 1 << 3 != 0,
            truncate: byte & 1 << 4 != 0,
            append: byte & 1 << 5 != 0,
        })
    }
}

/// Dati tra un file e la memoria condivisa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    /// Numero ricevuto con [`Reply::Opened`].
    pub file: u32,
    /// Posizione nel file.
    pub position: u64,
    /// Posizione nella memoria.
    pub offset: u32,
    pub length: u32,
}

/// Blocco di una parte di un file. È un avviso per gli altri programmi: letture e scritture non lo controllano.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    Free,
    /// Più programmi insieme, se nessuno ha quello esclusivo.
    Shared,
    /// Un solo programma.
    Exclusive,
}

/// A chi appartiene un blocco. Quelli di tipo diverso non si ostacolano.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Al client, qualunque file aperto usi. Finisce quando chiude l'ultimo.
    Client,
    /// Al file aperto, fino alla sua chiusura.
    File,
}

/// Byte da `start`, compreso, a `end`, escluso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bytes {
    pub start: u64,
    pub end: u64,
}

/// Richiesta di un client. I percorsi usano `/` tra i nomi; quello vuoto indica la cartella del
/// canale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    /// Consegna la memoria per le richieste successive, con l'handle nel messaggio. Sostituisce la
    /// precedente. Risposta: [`Reply::Done`].
    Attach,
    /// Risposta: [`Reply::Space`].
    Space,
    /// Apre un file, o una cartella in sola lettura. Risposta: [`Reply::Opened`].
    Open { options: Options, path: &'a [u8] },
    /// Risposta: [`Reply::Done`].
    Close { file: u32 },
    /// Copia dal file alla memoria. Risposta: [`Reply::Count`], minore della richiesta solo alla fine
    /// del file.
    Read(Transfer),
    /// Copia dalla memoria al file. Risposta: [`Reply::Count`]. Durante la richiesta la memoria non
    /// va modificata.
    Write(Transfer),
    /// Risposta: [`Reply::Info`].
    Info { file: u32 },
    /// Risposta: [`Reply::Done`].
    SetLength { file: u32, length: u64 },
    /// Scrive in memoria gli elementi di una cartella aperta, nel formato di [`entries`]. Risposta:
    /// [`Reply::Listed`].
    List {
        file: u32,
        position: Position,
        offset: u32,
        length: u32,
    },
    /// Risposta: [`Reply::Done`].
    CreateDirectory { path: &'a [u8] },
    /// Elimina un file o una cartella vuota, del tipo indicato. Risposta: [`Reply::Done`].
    Remove { kind: Kind, path: &'a [u8] },
    /// Risposta: [`Reply::Done`].
    Rename { from: &'a [u8], to: &'a [u8] },
    /// Come [`Self::Rename`], ma non sostituisce nulla: se `to` esiste l'errore è [`FileError::Exists`]. Risposta:
    /// [`Reply::Done`].
    RenameNew { from: &'a [u8], to: &'a [u8] },
    /// Rende permanenti tutte le modifiche già concluse. Risposta: [`Reply::Done`].
    Sync,
    /// Chiede un canale limitato a una cartella interna. Risposta: [`Reply::Shared`].
    Share { access: Access, path: &'a [u8] },
    /// Blocca o libera una parte di un file aperto, anche oltre la sua fine. Non attende: se un altro client ne ha
    /// già una incompatibile l'errore è [`Error::Busy`]. Risposta: [`Reply::Done`].
    Lock {
        file: u32,
        lock: Lock,
        range: Bytes,
        scope: Scope,
        /// Vero per sapere se riuscirebbe, senza cambiare nulla.
        tries: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Done,
    Space(Space),
    Opened {
        file: u32,
        info: Info,
    },
    Info(Info),
    Count(u32),
    Listed {
        /// Punto da cui continuare.
        position: Position,
        /// Byte scritti in memoria.
        length: u32,
    },
    /// Handle: il canale.
    Shared,
    Error(Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    File(FileError),
    /// Il canale o il file aperto non danno questo diritto.
    Denied,
    /// Troppi file aperti o troppi client.
    Limit,
    /// Il numero non indica un file aperto.
    Closed,
    /// Formato della richiesta errato, oppure memoria assente, troppo piccola o senza i diritti.
    Request,
    /// Un altro client ha bloccato quella parte del file.
    Busy,
}

impl From<FileError> for Error {
    fn from(error: FileError) -> Self {
        Self::File(error)
    }
}

const ERRORS: [Error; 18] = [
    Error::Denied,
    Error::Limit,
    Error::Closed,
    Error::Request,
    Error::File(FileError::NotFound),
    Error::File(FileError::Exists),
    Error::File(FileError::NotDirectory),
    Error::File(FileError::IsDirectory),
    Error::File(FileError::NotEmpty),
    Error::File(FileError::Invalid),
    Error::File(FileError::TooLarge),
    Error::File(FileError::Full),
    Error::File(FileError::Memory),
    Error::File(FileError::ReadOnly),
    Error::File(FileError::Unsupported),
    Error::File(FileError::Damaged),
    Error::File(FileError::Device),
    Error::Busy,
];

impl Error {
    /// Posizione in [`ERRORS`].
    #[must_use]
    pub fn to_byte(self) -> u8 {
        let index = ERRORS.iter().position(|error| *error == self);
        index.map_or(u8::MAX, |index| index as u8)
    }

    #[must_use]
    pub fn from_byte(byte: u8) -> Option<Self> {
        ERRORS.get(usize::from(byte)).copied()
    }
}

impl<'a> Request<'a> {
    /// Interpreta tipo e dati di un messaggio. `None` se il formato è errato.
    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let request = match kind {
            1 => Self::Attach,
            2 => Self::Space,
            3 => Self::Open {
                options: Options::from_byte(reader.byte()?)?,
                path: reader.path()?,
            },
            4 => Self::Close {
                file: reader.u32()?,
            },
            5 => Self::Read(reader.transfer()?),
            6 => Self::Write(reader.transfer()?),
            7 => Self::Info {
                file: reader.u32()?,
            },
            8 => Self::SetLength {
                file: reader.u32()?,
                length: reader.u64()?,
            },
            9 => Self::List {
                file: reader.u32()?,
                position: reader.position()?,
                offset: reader.u32()?,
                length: reader.u32()?,
            },
            10 => Self::CreateDirectory {
                path: reader.path()?,
            },
            11 => Self::Remove {
                kind: reader.kind()?,
                path: reader.path()?,
            },
            12 | 16 => {
                let (from, to) = (reader.path()?, reader.path()?);
                if from.len() + to.len() > MAX_PATH {
                    return None;
                }
                if kind == 12 {
                    Self::Rename { from, to }
                } else {
                    Self::RenameNew { from, to }
                }
            }
            13 => Self::Sync,
            14 => Self::Share {
                access: Access::from_byte(reader.byte()?)?,
                path: reader.path()?,
            },
            15 => {
                let file = reader.u32()?;
                let options = reader.byte()?;
                Self::Lock {
                    file,
                    lock: match options & 3 {
                        0 => Lock::Free,
                        1 => Lock::Shared,
                        2 => Lock::Exclusive,
                        _ => return None,
                    },
                    scope: if options & 1 << 2 == 0 {
                        Scope::Client
                    } else {
                        Scope::File
                    },
                    tries: match options >> 3 {
                        0 => false,
                        1 => true,
                        _ => return None,
                    },
                    range: Bytes {
                        start: reader.u64()?,
                        end: reader.u64()?,
                    },
                }
            }
            _ => return None,
        };
        reader.0.is_empty().then_some(request)
    }

    /// Scrive i dati del messaggio. Restituisce tipo e lunghezza, o `None` se un percorso è troppo
    /// lungo.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> Option<(u32, usize)> {
        let mut writer = Writer::new(buffer);
        let kind = match *self {
            Self::Attach => 1,
            Self::Space => 2,
            Self::Open { options, path } => {
                writer.byte(options.to_byte());
                writer.path(path)?;
                3
            }
            Self::Close { file } => {
                writer.u32(file);
                4
            }
            Self::Read(transfer) => {
                writer.transfer(&transfer);
                5
            }
            Self::Write(transfer) => {
                writer.transfer(&transfer);
                6
            }
            Self::Info { file } => {
                writer.u32(file);
                7
            }
            Self::SetLength { file, length } => {
                writer.u32(file);
                writer.u64(length);
                8
            }
            Self::List {
                file,
                position,
                offset,
                length,
            } => {
                writer.u32(file);
                writer.position(position);
                writer.u32(offset);
                writer.u32(length);
                9
            }
            Self::CreateDirectory { path } => {
                writer.path(path)?;
                10
            }
            Self::Remove { kind, path } => {
                writer.kind(kind);
                writer.path(path)?;
                11
            }
            Self::Rename { from, to } | Self::RenameNew { from, to } => {
                if from.len() + to.len() > MAX_PATH {
                    return None;
                }
                writer.path(from)?;
                writer.path(to)?;
                if matches!(self, Self::Rename { .. }) {
                    12
                } else {
                    16
                }
            }
            Self::Sync => 13,
            Self::Share { access, path } => {
                writer.byte(access.to_byte());
                writer.path(path)?;
                14
            }
            Self::Lock {
                file,
                lock,
                range,
                scope,
                tries,
            } => {
                let lock = match lock {
                    Lock::Free => 0,
                    Lock::Shared => 1,
                    Lock::Exclusive => 2,
                };
                writer.u32(file);
                writer.byte(lock | u8::from(scope == Scope::File) << 2 | u8::from(tries) << 3);
                writer.u64(range.start);
                writer.u64(range.end);
                15
            }
        };
        Some((kind, writer.length()))
    }
}

impl Reply {
    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let reply = match kind {
            1 => Self::Done,
            2 => Self::Space(Space {
                total: reader.u64()?,
                free: reader.u64()?,
            }),
            3 => Self::Opened {
                file: reader.u32()?,
                info: reader.info()?,
            },
            4 => Self::Info(reader.info()?),
            5 => Self::Count(reader.u32()?),
            6 => Self::Listed {
                position: reader.position()?,
                length: reader.u32()?,
            },
            7 => Self::Shared,
            8 => Self::Error(Error::from_byte(reader.byte()?)?),
            _ => return None,
        };
        reader.0.is_empty().then_some(reply)
    }

    /// Scrive i dati del messaggio. Restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        let mut writer = Writer::new(buffer);
        let kind = match self {
            Self::Done => 1,
            Self::Space(space) => {
                writer.u64(space.total);
                writer.u64(space.free);
                2
            }
            Self::Opened { file, info } => {
                writer.u32(*file);
                writer.info(info);
                3
            }
            Self::Info(info) => {
                writer.info(info);
                4
            }
            Self::Count(count) => {
                writer.u32(*count);
                5
            }
            Self::Listed { position, length } => {
                writer.position(*position);
                writer.u32(*length);
                6
            }
            Self::Shared => 7,
            Self::Error(error) => {
                writer.byte(error.to_byte());
                8
            }
        };
        (kind, writer.length())
    }
}

/// Elementi di una cartella nella memoria condivisa, uno dopo l'altro: tipo su un byte, lunghezza del
/// nome su un byte, numero su 8 byte e nome.
pub mod entries {
    use nova_vfs::{Kind, MAX_NAME, Node};

    const HEADER: usize = 10;
    /// Spazio che basta sempre per un elemento.
    pub const MAX_ENTRY: usize = HEADER + MAX_NAME;

    /// Aggiunge un elemento all'inizio di `target` e ne restituisce la lunghezza, o `None` se non
    /// c'è posto.
    pub fn encode(target: &mut [u8], name: &[u8], node: Node, kind: Kind) -> Option<usize> {
        let length = u8::try_from(name.len()).ok()?;
        let target = target.get_mut(..HEADER + name.len())?;
        target[0] = super::wire::kind_to_byte(kind);
        target[1] = length;
        target[2..HEADER].copy_from_slice(&node.0.to_le_bytes());
        target[HEADER..].copy_from_slice(name);
        Some(target.len())
    }

    /// Legge il primo elemento. Restituisce nome, numero, tipo e il resto dei dati, o `None` se sono
    /// finiti o errati.
    #[must_use]
    pub fn decode(data: &[u8]) -> Option<(&[u8], Node, Kind, &[u8])> {
        let (header, rest) = data.split_first_chunk::<HEADER>()?;
        let kind = super::wire::kind_from_byte(header[0])?;
        let (name, rest) = rest.split_at_checked(header[1].into())?;
        let (_, node) = header.split_last_chunk()?;
        Some((name, Node(u64::from_le_bytes(*node)), kind, rest))
    }
}

#[cfg(test)]
mod tests;

//! Come le Impostazioni e la scrivania comandano la ricerca di nuove versioni del sistema.
//!
//! Il programma che cerca ha la rete e il servizio `aggiornamenti`; chi mostra le finestre riceve solo questo canale.
//! Ogni richiesta ha una risposta immediata: ciò che richiede tempo si segue con [`State`].

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod client;

#[cfg(target_os = "nova")]
pub use client::{Error, Search};

/// Nome del canale.
pub const SERVICE: &str = "ricerca-aggiornamenti";
pub const PROTOCOL: u32 = u32::from_le_bytes(*b"CERC");
/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 80;

pub type Version = [u32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    GetState,
    /// Un altro canale, con gli stessi diritti. Risposta: [`Reply::Shared`].
    Share,
    /// Accende o spegne la ricerca giornaliera. Vale per chi usa la sessione.
    SetDaily(bool),
    /// Cerca adesso, anche se la ricerca giornaliera è spenta.
    Search,
    /// Scarica e installa la versione trovata. Serve il biglietto che il servizio di identità dà a un amministratore
    /// per le installazioni.
    Install([u8; 16]),
    /// Interrompe lo scaricamento.
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    State(State),
    /// Con il canale.
    Shared,
    /// L'operazione è cominciata, o è già finita.
    Accepted,
    /// Un'altra operazione è in corso.
    Busy,
    /// La richiesta non è valida, non c'è nulla da installare o la scelta non si può conservare.
    Refused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub choice: Choice,
    /// Questa copia di NOVA OS sa da dove scaricare le nuove versioni. Altrimenti non si può cercare nulla.
    pub is_configured: bool,
    pub activity: Activity,
    /// Esito dell'ultima operazione finita da quando la sessione è aperta.
    pub outcome: Option<Outcome>,
    /// Secondi dal 1970 dell'ultima ricerca riuscita.
    pub last_search: Option<u64>,
    /// Versione da installare. Si conserva tra una sessione e l'altra.
    pub found: Option<Found>,
    /// Cambia insieme al resto.
    pub revision: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    /// Non si è ancora chiesto: nel frattempo non si cerca nulla.
    #[default]
    Unasked,
    Off,
    Daily,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Idle,
    Searching,
    /// Byte già arrivati e in tutto. Finché non si conoscono sono zero.
    Installing {
        done: u64,
        total: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub version: Version,
    /// Byte da scaricare.
    pub length: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Il computer ha già la versione più recente.
    Latest,
    /// C'è una versione nuova: è in [`State::found`].
    Found,
    /// L'ultima versione pubblicata si è già provata su questo computer e non funziona.
    Unusable(Version),
    /// Il prossimo avvio proverà questa versione.
    Installed(Version),
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Il server non si raggiunge, o la connessione si è interrotta troppe volte.
    Network,
    /// Il server non ha i file, o risponde in un modo che non si capisce.
    Server,
    /// L'annuncio è scaduto. Succede anche se l'ora del computer è sbagliata.
    Expired,
    /// I file non sono firmati da chi pubblica NOVA OS, oppure sono alterati.
    Untrusted,
    /// Il biglietto non è valido o è scaduto.
    Denied,
    /// Un'altra versione si sta installando, o quella in uso è ancora in prova.
    Busy,
    /// Il sistema non può installare la versione.
    System,
    /// L'utente ha interrotto lo scaricamento.
    Cancelled,
}

/// Scrive un messaggio, un campo dopo l'altro.
struct Writer<'a> {
    data: &'a mut [u8; MAX_LENGTH],
    length: usize,
}

impl Writer<'_> {
    /// [`MAX_LENGTH`] basta per il messaggio più lungo: lo controlla una prova.
    fn put(&mut self, bytes: &[u8]) {
        let end = self.length + bytes.len();
        self.data[self.length..end].copy_from_slice(bytes);
        self.length = end;
    }

    fn put_version(&mut self, version: Version) {
        for number in version {
            self.put(&number.to_le_bytes());
        }
    }
}

/// Toglie dall'inizio di un messaggio i campi, uno alla volta.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (field, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*field)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take().map(u8::from_le_bytes)
    }

    fn number(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }

    fn flag(&mut self) -> Option<bool> {
        match self.byte()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn version(&mut self) -> Option<Version> {
        let mut version = Version::default();
        for number in &mut version {
            *number = u32::from_le_bytes(self.take()?);
        }
        Some(version)
    }
}

impl Request {
    /// Tipo e lunghezza.
    pub fn encode(&self, data: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        let mut writer = Writer { data, length: 0 };
        let kind = match self {
            Self::GetState => 1,
            Self::Share => 2,
            Self::SetDaily(is_daily) => {
                writer.put(&[u8::from(*is_daily)]);
                3
            }
            Self::Search => 4,
            Self::Install(ticket) => {
                writer.put(ticket);
                5
            }
            Self::Cancel => 6,
        };
        (kind, writer.length)
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let request = match kind {
            1 => Self::GetState,
            2 => Self::Share,
            3 => Self::SetDaily(reader.flag()?),
            4 => Self::Search,
            5 => Self::Install(reader.take()?),
            6 => Self::Cancel,
            _ => return None,
        };
        reader.0.is_empty().then_some(request)
    }
}

impl Reply {
    /// Tipo e lunghezza.
    pub fn encode(&self, data: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        let mut writer = Writer { data, length: 0 };
        let kind = match self {
            Self::State(state) => {
                state.write(&mut writer);
                1
            }
            Self::Shared => 2,
            Self::Accepted => 3,
            Self::Busy => 4,
            Self::Refused => 5,
        };
        (kind, writer.length)
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let mut reader = Reader(data);
        let reply = match kind {
            1 => Self::State(State::read(&mut reader)?),
            2 => Self::Shared,
            3 => Self::Accepted,
            4 => Self::Busy,
            5 => Self::Refused,
            _ => return None,
        };
        reader.0.is_empty().then_some(reply)
    }
}

impl State {
    fn write(&self, writer: &mut Writer<'_>) {
        writer.put(&self.revision.to_le_bytes());
        writer.put(&[
            match self.choice {
                Choice::Unasked => 0,
                Choice::Off => 1,
                Choice::Daily => 2,
            },
            u8::from(self.is_configured),
        ]);
        match self.activity {
            Activity::Idle => writer.put(&[0]),
            Activity::Searching => writer.put(&[1]),
            Activity::Installing { done, total } => {
                writer.put(&[2]);
                writer.put(&done.to_le_bytes());
                writer.put(&total.to_le_bytes());
            }
        }
        match self.outcome {
            None => writer.put(&[0]),
            Some(Outcome::Latest) => writer.put(&[1]),
            Some(Outcome::Found) => writer.put(&[2]),
            Some(Outcome::Unusable(version)) => {
                writer.put(&[3]);
                writer.put_version(version);
            }
            Some(Outcome::Installed(version)) => {
                writer.put(&[4]);
                writer.put_version(version);
            }
            Some(Outcome::Failed(failure)) => writer.put(&[5, failure.number()]),
        }
        writer.put(&[u8::from(self.last_search.is_some())]);
        if let Some(time) = self.last_search {
            writer.put(&time.to_le_bytes());
        }
        writer.put(&[u8::from(self.found.is_some())]);
        if let Some(found) = self.found {
            writer.put_version(found.version);
            writer.put(&found.length.to_le_bytes());
        }
    }

    fn read(reader: &mut Reader<'_>) -> Option<Self> {
        Some(Self {
            revision: u32::from_le_bytes(reader.take()?),
            choice: match reader.byte()? {
                0 => Choice::Unasked,
                1 => Choice::Off,
                2 => Choice::Daily,
                _ => return None,
            },
            is_configured: reader.flag()?,
            activity: match reader.byte()? {
                0 => Activity::Idle,
                1 => Activity::Searching,
                2 => Activity::Installing {
                    done: reader.number()?,
                    total: reader.number()?,
                },
                _ => return None,
            },
            outcome: match reader.byte()? {
                0 => None,
                1 => Some(Outcome::Latest),
                2 => Some(Outcome::Found),
                3 => Some(Outcome::Unusable(reader.version()?)),
                4 => Some(Outcome::Installed(reader.version()?)),
                5 => Some(Outcome::Failed(Failure::from_number(reader.byte()?)?)),
                _ => return None,
            },
            last_search: if reader.flag()? {
                Some(reader.number()?)
            } else {
                None
            },
            found: if reader.flag()? {
                Some(Found {
                    version: reader.version()?,
                    length: reader.number()?,
                })
            } else {
                None
            },
        })
    }
}

impl Failure {
    const ALL: [Self; 8] = [
        Self::Network,
        Self::Server,
        Self::Expired,
        Self::Untrusted,
        Self::Denied,
        Self::Busy,
        Self::System,
        Self::Cancelled,
    ];

    /// Posizione in [`Self::ALL`].
    const fn number(self) -> u8 {
        self as u8
    }

    fn from_number(number: u8) -> Option<Self> {
        Self::ALL.get(usize::from(number)).copied()
    }
}

#[cfg(test)]
mod tests;

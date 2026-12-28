use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{Phase, Point};
use nova_interaction::Operation;
use nova_preferences::Gestures;

/// Nome del servizio.
pub const SERVICE: &str = "gesti";
pub const PROTOCOL: u32 = 0x4745_0001;
/// Dati di una richiesta o di una risposta.
pub const MAX_LENGTH: usize = 1024;
/// Cambiamenti di uno stesso istante.
pub const MAX_CHANGES: usize = 64;
/// Tipo di ogni risposta.
pub const REPLY: u32 = 100;

const FRAME: u32 = 1;
const RESET: u32 = 2;
const CONFIGURE: u32 = 3;
const APPLICATION: u32 = 4;
/// Byte di un cambiamento: dito, fase e posizione.
const CHANGE: usize = 11;

/// Un dito che si appoggia, si sposta o si alza.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    /// Numero del dito tra tutti i dispositivi.
    pub finger: u16,
    pub phase: Phase,
    pub position: Point,
}

/// Cambiamenti di uno stesso istante, al massimo [`MAX_CHANGES`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub time: Duration,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Frame(Frame),
    /// Identificativo dell'applicazione su cui inizia un gesto, vuoto se non ce n'è una. Precede le sue dita.
    Application(String),
    /// Le dita sono scomparse: il gesto in corso non vale più.
    Reset,
    /// Le scelte dell'utente. Il gesto in corso non vale più.
    Configure(Gestures),
}

/// Ciò che il servizio grafico deve fare dopo una richiesta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Il gesto è del sistema: la finestra non deve più riceverlo.
    pub is_claimed: bool,
    /// Il gesto si è concluso.
    pub finished: Option<Operation>,
}

impl Request {
    /// Restituisce il tipo della richiesta e la lunghezza dei dati, scritti all'inizio di `data`.
    pub fn encode(&self, data: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        let frame = match self {
            Self::Frame(frame) => frame,
            Self::Reset => return (RESET, 0),
            Self::Configure(gestures) => {
                let text = gestures.to_string();
                // Il testo ha un limite inferiore a quello dei messaggi.
                let length = text.len().min(MAX_LENGTH);
                data[..length].copy_from_slice(&text.as_bytes()[..length]);
                return (CONFIGURE, length);
            }
            Self::Application(name) => {
                let length = name.len().min(MAX_LENGTH);
                data[..length].copy_from_slice(&name.as_bytes()[..length]);
                return (APPLICATION, length);
            }
        };
        let (time, records) = data.split_at_mut(8);
        let nanoseconds = u64::try_from(frame.time.as_nanos()).unwrap_or(u64::MAX);
        time.copy_from_slice(&nanoseconds.to_le_bytes());
        let mut length = 8;
        let records = records.as_chunks_mut::<CHANGE>().0.iter_mut();
        for (change, record) in frame.changes.iter().take(MAX_CHANGES).zip(records) {
            let [f0, f1] = change.finger.to_le_bytes();
            let [x0, x1, x2, x3] = change.position.x.to_le_bytes();
            let [y0, y1, y2, y3] = change.position.y.to_le_bytes();
            let phase = match change.phase {
                Phase::Down => 0,
                Phase::Moved => 1,
                Phase::Up => 2,
                Phase::Cancelled => 3,
            };
            *record = [f0, f1, phase, x0, x1, x2, x3, y0, y1, y2, y3];
            length += CHANGE;
        }
        (FRAME, length)
    }

    /// `None` se la richiesta non segue il protocollo.
    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (RESET, []) => return Some(Self::Reset),
            (CONFIGURE, text) => {
                let text = core::str::from_utf8(text).ok()?;
                return Gestures::parse(text).ok().map(Self::Configure);
            }
            (APPLICATION, name) => {
                let name = core::str::from_utf8(name).ok()?;
                return Some(Self::Application(name.into()));
            }
            (FRAME, _) => {}
            _ => return None,
        }
        let (time, records) = data.split_first_chunk()?;
        let (records, []) = records.as_chunks::<CHANGE>() else {
            return None;
        };
        if records.len() > MAX_CHANGES {
            return None;
        }
        let changes = records.iter().map(|record| {
            let [f0, f1, phase, x0, x1, x2, x3, y0, y1, y2, y3] = *record;
            let phase = match phase {
                0 => Phase::Down,
                1 => Phase::Moved,
                2 => Phase::Up,
                3 => Phase::Cancelled,
                _ => return None,
            };
            Some(Change {
                finger: u16::from_le_bytes([f0, f1]),
                phase,
                position: Point {
                    x: i32::from_le_bytes([x0, x1, x2, x3]),
                    y: i32::from_le_bytes([y0, y1, y2, y3]),
                },
            })
        });
        Some(Self::Frame(Frame {
            time: Duration::from_nanos(u64::from_le_bytes(*time)),
            changes: changes.collect::<Option<_>>()?,
        }))
    }
}

impl Outcome {
    /// Restituisce la lunghezza dei dati, scritti all'inizio di `data`: un byte e il nome dell'operazione.
    pub fn encode(&self, data: &mut [u8; MAX_LENGTH]) -> usize {
        let [is_claimed, text @ ..] = data;
        *is_claimed = self.is_claimed.into();
        let name = self.finished.map_or("", Operation::name).as_bytes();
        let length = name.len().min(text.len());
        text[..length].copy_from_slice(&name[..length]);
        1 + length
    }

    /// `None` se la risposta non segue il protocollo.
    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let (REPLY, [is_claimed @ (0 | 1), name @ ..]) = (kind, data) else {
            return None;
        };
        let finished = match core::str::from_utf8(name).ok()? {
            "" => None,
            name => Some(Operation::from_name(name)?),
        };
        Some(Self {
            is_claimed: *is_claimed == 1,
            finished,
        })
    }
}

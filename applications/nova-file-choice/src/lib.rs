//! Scelta di un file da parte dell'utente.
//!
//! Un programma non vede i documenti: chiede al gestore delle applicazioni di aprire la finestra di sistema, e
//! riceve un canale verso di lei, [`Pending`]. L'utente sceglie, e per quel canale arriva **una copia** del file, con
//! il solo nome: non la sua cartella. Per salvarne uno il programma consegna il contenuto e un nome proposto, e riceve
//! quello scelto. Un file grande arriva a parti, con [`Parts`]. A chi
//! può già usare i documenti basta il percorso, con [`Pending::path`]. Se l'utente rinuncia il canale si chiude. **Protocollo provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod protocol;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CallError, Rights};

pub use protocol::{MAX_FILE, PART, Wanted};
use protocol::{MAX_LENGTH, PROTOCOL};

/// Nome con cui la finestra riceve il canale verso chi ha chiesto il file.
pub const SERVICE: &str = "scelta-file";
/// Secondo argomento della finestra, quando chi ha chiesto il file può già usare i documenti.
pub const DOCUMENTS: &str = "documenti";
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Il programma invia la richiesta appena riceve il canale.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
/// Una parte può arrivare da un disco lento.
const READING: Option<Duration> = Some(Duration::from_secs(30));
const PAGE: usize = 4096;

/// Copia di un file scelto dall'utente.
#[derive(Clone, PartialEq, Eq)]
pub struct Chosen {
    pub name: String,
    pub content: Vec<u8>,
}

/// Il contenuto non deve finire nei registri.
impl core::fmt::Debug for Chosen {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "Chosen({} byte)", self.content.len())
    }
}

/// Canale di chi ha chiesto un file, finché l'utente non decide.
#[derive(Debug)]
pub struct Pending(Channel);

impl Pending {
    /// Dice alla finestra che file serve. Il canale è quello di `nova_display_client::Door::choose_file`.
    pub fn new(channel: Channel, wanted: &Wanted) -> Result<Self, CallError> {
        Self::request(channel, protocol::OPEN, wanted)
    }

    /// Come [`Self::new`], per un file di qualunque grandezza, che arriva con [`Self::take_parts`].
    pub fn in_parts(channel: Channel, wanted: &Wanted) -> Result<Self, CallError> {
        Self::request(channel, protocol::OPEN_PARTS, wanted)
    }

    fn request(channel: Channel, kind: u32, wanted: &Wanted) -> Result<Self, CallError> {
        let mut data = [0; MAX_LENGTH];
        let length = wanted.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        channel.send(&mut message, NOW)?;
        Ok(Self(channel))
    }

    /// Consegna alla finestra il file da salvare. Il canale è quello di `nova_display_client::Door::save_file`.
    pub fn save(channel: Channel, name: &str, content: &[u8]) -> Result<Self, CallError> {
        send(&channel, protocol::SAVE, name, content)?;
        Ok(Self(channel))
    }

    /// Dopo [`Self::save`]: il nome del file salvato, o niente se l'utente ha rinunciato. Assente finché non decide.
    pub fn saved(&self) -> Option<Option<String>> {
        self.text(protocol::SAVED)
    }

    fn text(&self, kind: u32) -> Option<Option<String>> {
        let mut data = [0; MAX_LENGTH];
        match self.0.receive(&mut data, NOW) {
            Err(CallError::TimedOut) => None,
            Ok(received) if (received.protocol, received.kind) == (PROTOCOL, kind) => {
                let text = str::from_utf8(&data[..received.length]).ok();
                Some(text.filter(|text| !text.is_empty()).map(Into::into))
            }
            _ => Some(None),
        }
    }

    /// Chiede quale file aprire. Risponde solo se il programma ha il permesso di usare i documenti, con [`Self::path`]. Il
    /// canale è quello di `nova_display_client::Door::choose_file`.
    pub fn path_to_open(channel: Channel, wanted: &Wanted) -> Result<Self, CallError> {
        Self::request(channel, protocol::OPEN_PATH, wanted)
    }

    /// Come [`Self::path_to_open`], per un file che il programma creerà. `name` è il nome proposto.
    pub fn path_to_save(channel: Channel, name: &str) -> Result<Self, CallError> {
        send_text(&channel, protocol::SAVE_PATH, name)?;
        Ok(Self(channel))
    }

    /// Come [`Self::path_to_open`], per una cartella. `.` sono i documenti stessi.
    pub fn path_of_folder(channel: Channel) -> Result<Self, CallError> {
        send_text(&channel, protocol::FOLDER_PATH, "")?;
        Ok(Self(channel))
    }

    /// Il percorso scelto, dalla cartella dei documenti, o niente se l'utente ha rinunciato. Assente finché non decide.
    pub fn path(&self) -> Option<Option<String>> {
        self.text(protocol::PATH)
    }

    /// Da attendere insieme agli eventi della propria finestra.
    #[must_use]
    pub fn handle(&self) -> &Handle {
        &self.0.0
    }

    /// Che cosa ha deciso l'utente, se lo ha fatto: un file, o niente se ha rinunciato.
    pub fn take(&self) -> Option<Option<Chosen>> {
        let mut data = [0; MAX_LENGTH];
        match self.0.receive(&mut data, NOW) {
            Err(CallError::TimedOut) => None,
            Ok(received) if (received.protocol, received.kind) == (PROTOCOL, protocol::FILE) => {
                let [memory, ..] = received.handles;
                let data = &data[..received.length];
                Some(memory.and_then(|memory| read(data, SharedMemory(memory))))
            }
            _ => Some(None),
        }
    }
}

impl Pending {
    /// Dopo [`Self::in_parts`]: il file scelto, o niente se l'utente ha rinunciato. Finché non decide restituisce
    /// l'attesa.
    pub fn take_parts(self) -> Result<Option<Parts>, Self> {
        let mut data = [0; MAX_LENGTH];
        let received = match self.0.receive(&mut data, NOW) {
            Err(CallError::TimedOut) => return Err(self),
            Ok(received) => received,
            Err(_) => return Ok(None),
        };
        if (received.protocol, received.kind) != (PROTOCOL, protocol::PARTS) {
            return Ok(None);
        }
        let [memory, ..] = received.handles;
        let memory = memory.and_then(|memory| SharedMemory(memory).map(false).ok());
        let memory = memory.filter(|memory| memory.length() == PART);
        let offered = protocol::decode_parts(&data[..received.length]);
        Ok(offered.zip(memory).map(|((length, name), memory)| Parts {
            name: name.into(),
            length,
            channel: self.0,
            memory,
        }))
    }
}

/// Un file scelto dall'utente, che la finestra legge una parte alla volta. Nel frattempo può cambiare: chi lo usa deve
/// controllarlo.
#[derive(Debug)]
pub struct Parts {
    pub name: String,
    pub length: u64,
    channel: Channel,
    memory: Mapping,
}

impl Parts {
    /// Riempie `buffer`, che contiene al massimo [`PART`] byte, da `offset` in poi. Restituisce quanti byte ha letto:
    /// meno solo alla fine del file. `None` se il file non si legge più.
    #[must_use]
    pub fn read(&self, offset: u64, buffer: &mut [u8]) -> Option<usize> {
        let mut message = Message {
            protocol: PROTOCOL,
            kind: protocol::GET,
            data: &offset.to_le_bytes(),
            ..Message::default()
        };
        self.channel.send(&mut message, NOW).ok()?;
        let mut data = [0; size_of::<u32>()];
        let received = self.channel.receive(&mut data, READING).ok()?;
        let is_expected = (received.protocol, received.kind, received.length)
            == (PROTOCOL, protocol::GOT, data.len());
        let count = u32::from_le_bytes(data) as usize;
        if !is_expected || count > PART {
            return None;
        }
        let count = count.min(buffer.len());
        self.memory.read(0, &mut buffer[..count]);
        Some(count)
    }
}

fn read(data: &[u8], memory: SharedMemory) -> Option<Chosen> {
    let (length, name) = protocol::decode_file(data)?;
    let mut content = vec![0; length];
    if length > 0 {
        let mapping = memory.map(false).ok()?;
        if mapping.length() < length {
            return None;
        }
        mapping.read(0, &mut content);
    }
    Some(Chosen {
        name: name.into(),
        content,
    })
}

/// Consegna una copia di un file, che chi la riceve può soltanto leggere.
fn send(channel: &Channel, kind: u32, name: &str, content: &[u8]) -> Result<(), CallError> {
    // Una memoria non può essere vuota.
    let memory = SharedMemory::new(content.len().max(1).next_multiple_of(PAGE))?;
    if !content.is_empty() {
        memory.map(true)?.write(0, content);
    }
    let handle = memory.0.duplicate(Rights::READ | Rights::TRANSFER)?;
    let mut data = [0; MAX_LENGTH];
    let length = protocol::encode_file(content.len(), name, &mut data);
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data: &data[..length],
        handles: [Some(handle), None, None, None],
    };
    channel.send(&mut message, NOW)
}

fn send_text(channel: &Channel, kind: u32, text: &str) -> Result<(), CallError> {
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data: &text.as_bytes()[..text.floor_char_boundary(MAX_LENGTH)],
        ..Message::default()
    };
    channel.send(&mut message, NOW)
}

/// Che cosa vuole il programma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Open(Wanted),
    /// Un file di qualunque grandezza, da consegnare a parti.
    OpenParts(Wanted),
    /// Un file da salvare, con il nome proposto.
    Save(Chosen),
    /// Quale file aprire. Come [`Self::SavePath`], vale solo per chi può già usare i documenti.
    OpenPath(Wanted),
    /// Dove creare un file, con il nome proposto.
    SavePath(String),
    /// Quale cartella dei documenti usare. Come sopra.
    FolderPath,
}

impl Request {
    /// Vero se il programma vuole sapere dove si trova il file.
    #[must_use]
    pub fn wants_path(&self) -> bool {
        matches!(
            self,
            Self::OpenPath(_) | Self::SavePath(_) | Self::FolderPath
        )
    }
}

/// L'altra parte: la finestra con cui l'utente sceglie.
#[derive(Debug)]
pub struct Asker(Channel);

impl Asker {
    /// Attende di sapere che cosa serve. `None` se il programma ha rinunciato o non segue il protocollo.
    #[must_use]
    pub fn new(channel: Channel) -> Option<(Self, Request)> {
        let mut data = [0; MAX_LENGTH];
        let received = channel.receive(&mut data, TIMEOUT).ok()?;
        let data = &data[..received.length];
        let request = match (received.protocol, received.kind) {
            (PROTOCOL, protocol::OPEN) => Request::Open(Wanted::decode(data)?),
            (PROTOCOL, protocol::OPEN_PARTS) => Request::OpenParts(Wanted::decode(data)?),
            (PROTOCOL, protocol::OPEN_PATH) => Request::OpenPath(Wanted::decode(data)?),
            (PROTOCOL, protocol::SAVE_PATH) => Request::SavePath(str::from_utf8(data).ok()?.into()),
            (PROTOCOL, protocol::FOLDER_PATH) => Request::FolderPath,
            (PROTOCOL, protocol::SAVE) => {
                let [memory, ..] = received.handles;
                Request::Save(read(data, SharedMemory(memory?))?)
            }
            _ => return None,
        };
        Some((Self(channel), request))
    }

    /// Pronto quando il programma non aspetta più: è finito, o ha rinunciato.
    #[must_use]
    pub fn handle(&self) -> &Handle {
        &self.0.0
    }

    /// Vero se il programma non aspetta più.
    #[must_use]
    pub fn is_gone(&self) -> bool {
        // Dopo la richiesta un programma non dice altro.
        !matches!(self.0.receive(&mut [], NOW), Err(CallError::TimedOut))
    }

    /// Consegna una copia del file, che il programma può soltanto leggere.
    pub fn send(&self, name: &str, content: &[u8]) -> Result<(), CallError> {
        send(&self.0, protocol::FILE, name, content)
    }

    /// Dice al programma quale file riceverà, a parti, con [`Self::serve`].
    pub fn offer(&self, name: &str, length: u64) -> Result<Offer, CallError> {
        let memory = SharedMemory::new(PART)?;
        let handle = memory.0.duplicate(Rights::READ | Rights::TRANSFER)?;
        let mapping = memory.map(true)?;
        let mut data = [0; MAX_LENGTH];
        let length = protocol::encode_parts(length, name, &mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind: protocol::PARTS,
            data: &data[..length],
            handles: [Some(handle), None, None, None],
        };
        self.0.send(&mut message, NOW)?;
        Ok(Offer(mapping))
    }

    /// Consegna le parti che il programma chiede, finché ne vuole. `read` riempie il buffer a partire dal byte indicato
    /// e restituisce quanti ne ha letti, o niente se il file non si legge più.
    pub fn serve(&self, offer: &Offer, mut read: impl FnMut(u64, &mut [u8]) -> Option<usize>) {
        let mut part = vec![0; PART];
        loop {
            let mut offset = [0; size_of::<u64>()];
            let Ok(received) = self.0.receive(&mut offset, None) else {
                return;
            };
            if (received.protocol, received.kind, received.length)
                != (PROTOCOL, protocol::GET, offset.len())
            {
                return;
            }
            let Some(count) = read(u64::from_le_bytes(offset), &mut part) else {
                return;
            };
            offer.0.write(0, &part[..count]);
            let mut message = Message {
                protocol: PROTOCOL,
                kind: protocol::GOT,
                data: &(count as u32).to_le_bytes(),
                ..Message::default()
            };
            if self.0.send(&mut message, NOW).is_err() {
                return;
            }
        }
    }

    /// Il file è salvato con questo nome.
    pub fn saved(&self, name: &str) -> Result<(), CallError> {
        send_text(&self.0, protocol::SAVED, name)
    }

    /// Il percorso scelto, dalla cartella dei documenti.
    pub fn give_path(&self, path: &str) -> Result<(), CallError> {
        // Un percorso interrotto indicherebbe un altro file.
        if path.len() > MAX_LENGTH {
            return Err(CallError::Argument);
        }
        send_text(&self.0, protocol::PATH, path)
    }
}

/// Memoria in cui arrivano le parti di un file.
#[derive(Debug)]
pub struct Offer(Mapping);

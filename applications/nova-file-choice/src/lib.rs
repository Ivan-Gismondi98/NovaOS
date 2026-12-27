//! Scelta di un file da parte dell'utente.
//!
//! Un programma non vede i documenti: chiede al gestore delle applicazioni di aprire la finestra di sistema, e
//! riceve un canale verso di lei, [`Pending`]. L'utente sceglie, e per quel canale arriva **una copia** del file, con
//! il solo nome: non la sua cartella. Se l'utente rinuncia il canale si chiude. **Protocollo provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod protocol;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::SharedMemory;
use nova_rt::{CallError, Rights};

pub use protocol::{MAX_FILE, Wanted};
use protocol::{MAX_LENGTH, PROTOCOL};

/// Nome con cui la finestra riceve il canale verso chi ha chiesto il file.
pub const SERVICE: &str = "scelta-file";
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Il programma invia la richiesta appena riceve il canale.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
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
        let mut data = [0; MAX_LENGTH];
        let length = wanted.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind: protocol::OPEN,
            data: &data[..length],
            ..Message::default()
        };
        channel.send(&mut message, NOW)?;
        Ok(Self(channel))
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

/// L'altra parte: la finestra con cui l'utente sceglie.
#[derive(Debug)]
pub struct Asker(Channel);

impl Asker {
    /// Attende di sapere che file serve. `None` se il programma ha rinunciato o non segue il protocollo.
    #[must_use]
    pub fn new(channel: Channel) -> Option<(Self, Wanted)> {
        let mut data = [0; MAX_LENGTH];
        let received = channel.receive(&mut data, TIMEOUT).ok()?;
        if (received.protocol, received.kind) != (PROTOCOL, protocol::OPEN) {
            return None;
        }
        let wanted = Wanted::decode(&data[..received.length])?;
        Some((Self(channel), wanted))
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
            kind: protocol::FILE,
            data: &data[..length],
            handles: [Some(handle), None, None, None],
        };
        self.0.send(&mut message, NOW)
    }
}

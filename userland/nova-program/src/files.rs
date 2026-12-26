//! Accesso a una cartella tramite il servizio dei file.

use nova_file_protocol::{MAX_LENGTH, PROTOCOL, Reply, Request, Transfer};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CallError, Rights};

pub use nova_file_protocol::{Access, Error as Refusal, Options, entries};
pub use nova_vfs::{Error as FileError, Info, Kind, Position};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Il servizio ha rifiutato la richiesta.
    Refused(Refusal),
    /// Il servizio non è raggiungibile, o mancano risorse.
    Call(CallError),
    /// La risposta non corrisponde alla richiesta.
    Reply,
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

/// Cartella concessa a questo programma. I percorsi partono da qui, senza `/` iniziale.
///
/// Gestisce una richiesta alla volta.
#[derive(Debug)]
pub struct Folder {
    channel: Channel,
    memory: Mapping,
}

impl Folder {
    /// `length` è la memoria per i contenuti, multipla di 4096: limita i byte di ogni trasferimento.
    pub fn new(channel: Channel, length: usize) -> Result<Self, Error> {
        let shared = SharedMemory::new(length)?;
        let rights = Rights::READ | Rights::WRITE | Rights::TRANSFER;
        let copy = shared.0.duplicate(rights)?;
        let mut folder = Self {
            channel,
            memory: shared.map(true)?,
        };
        match folder.exchange(Request::Attach, Some(copy))? {
            (Reply::Done, _) => Ok(folder),
            _ => Err(Error::Reply),
        }
    }

    fn exchange(
        &mut self,
        request: Request<'_>,
        handle: Option<Handle>,
    ) -> Result<(Reply, Option<Handle>), Error> {
        let mut data = [0; MAX_LENGTH];
        let Some((kind, length)) = request.encode(&mut data) else {
            // Percorso troppo lungo.
            return Err(Error::Refused(Refusal::File(FileError::Invalid)));
        };
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            handles: [handle, None, None, None],
        };
        self.channel.send(&mut message, None)?;
        let received = self.channel.receive(&mut data, None)?;
        let [handle, ..] = received.handles;
        let reply = Reply::decode(received.kind, &data[..received.length]);
        match reply.filter(|_| received.protocol == PROTOCOL) {
            Some(Reply::Error(refusal)) => Err(Error::Refused(refusal)),
            Some(reply) => Ok((reply, handle)),
            None => Err(Error::Reply),
        }
    }

    fn perform(&mut self, request: Request<'_>) -> Result<(), Error> {
        match self.exchange(request, None)? {
            (Reply::Done, _) => Ok(()),
            _ => Err(Error::Reply),
        }
    }

    /// Restituisce il numero del file aperto, da chiudere con [`Self::close`].
    pub fn open(&mut self, options: Options, path: &[u8]) -> Result<(u32, Info), Error> {
        match self.exchange(Request::Open { options, path }, None)? {
            (Reply::Opened { file, info }, _) => Ok((file, info)),
            _ => Err(Error::Reply),
        }
    }

    pub fn close(&mut self, file: u32) -> Result<(), Error> {
        self.perform(Request::Close { file })
    }

    /// Legge fino a riempire `target` o la memoria condivisa. Zero indica la fine del file.
    pub fn read(&mut self, file: u32, position: u64, target: &mut [u8]) -> Result<usize, Error> {
        let length = target.len().min(self.memory.length());
        let request = Request::Read(transfer(file, position, length));
        let count = self.count(request, length)?;
        self.memory.read(0, &mut target[..count]);
        Ok(count)
    }

    /// Scrive ciò che trova posto nella memoria condivisa e ne restituisce la lunghezza.
    pub fn write(&mut self, file: u32, position: u64, source: &[u8]) -> Result<usize, Error> {
        let length = source.len().min(self.memory.length());
        self.memory.write(0, &source[..length]);
        self.count(Request::Write(transfer(file, position, length)), length)
    }

    fn count(&mut self, request: Request<'_>, limit: usize) -> Result<usize, Error> {
        match self.exchange(request, None)? {
            (Reply::Count(count), _) if count as usize <= limit => Ok(count as usize),
            _ => Err(Error::Reply),
        }
    }

    pub fn info(&mut self, file: u32) -> Result<Info, Error> {
        match self.exchange(Request::Info { file }, None)? {
            (Reply::Info(info), _) => Ok(info),
            _ => Err(Error::Reply),
        }
    }

    pub fn set_length(&mut self, file: u32, length: u64) -> Result<(), Error> {
        self.perform(Request::SetLength { file, length })
    }

    /// Copia in `target` i prossimi elementi di una cartella aperta, nel formato di [`entries`], e ne
    /// restituisce la lunghezza. `target` deve contenere almeno un elemento. `position` avanza; quando
    /// vale [`Position::End`] sono finiti.
    pub fn list(
        &mut self,
        file: u32,
        position: &mut Position,
        target: &mut [u8],
    ) -> Result<usize, Error> {
        let limit = target.len().min(self.memory.length());
        let request = Request::List {
            file,
            position: *position,
            offset: 0,
            length: limit as u32,
        };
        match self.exchange(request, None)? {
            (
                Reply::Listed {
                    position: next,
                    length,
                },
                _,
            ) if length as usize <= limit => {
                *position = next;
                let length = length as usize;
                self.memory.read(0, &mut target[..length]);
                Ok(length)
            }
            _ => Err(Error::Reply),
        }
    }

    pub fn create_directory(&mut self, path: &[u8]) -> Result<(), Error> {
        self.perform(Request::CreateDirectory { path })
    }

    pub fn remove(&mut self, kind: Kind, path: &[u8]) -> Result<(), Error> {
        self.perform(Request::Remove { kind, path })
    }

    pub fn rename(&mut self, from: &[u8], to: &[u8]) -> Result<(), Error> {
        self.perform(Request::Rename { from, to })
    }

    /// Rende permanenti tutte le modifiche già concluse.
    pub fn sync(&mut self) -> Result<(), Error> {
        self.perform(Request::Sync)
    }

    /// Canale per una cartella interna, con diritti uguali o minori, da passare a un altro programma.
    pub fn share(&mut self, access: Access, path: &[u8]) -> Result<Channel, Error> {
        match self.exchange(Request::Share { access, path }, None)? {
            (Reply::Shared, Some(handle)) => Ok(Channel(handle)),
            _ => Err(Error::Reply),
        }
    }
}

fn transfer(file: u32, position: u64, length: usize) -> Transfer {
    Transfer {
        file,
        position,
        offset: 0,
        length: length as u32,
    }
}

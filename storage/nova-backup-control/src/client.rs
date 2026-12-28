//! Accesso al programma delle copie, da una pagina che non deve fermarsi.

use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message};

use crate::{CopyId, Disk, Item, MAX_LENGTH, PROTOCOL, Reply, Request, Saved, State};

/// Il programma risponde sempre subito, anche mentre copia.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Busy,
    Refused,
    /// Il programma non c'è, non risponde o non rispetta il protocollo.
    Unavailable,
}

impl From<CallError> for Error {
    fn from(_: CallError) -> Self {
        Self::Unavailable
    }
}

/// Canale verso il programma delle copie.
#[derive(Debug)]
pub struct Backups(pub Channel);

impl Backups {
    pub fn state(&self) -> Result<State, Error> {
        match self.ask(&Request::GetState)? {
            Reply::State(state) => Ok(state),
            _ => Err(Error::Unavailable),
        }
    }

    pub fn disks(&self) -> Result<Vec<Disk>, Error> {
        let mut disks = Vec::new();
        for index in 0..u8::MAX {
            match self.ask(&Request::GetDisk(index))? {
                Reply::Disk(Some(disk)) => disks.push(disk),
                Reply::Disk(None) => break,
                _ => return Err(Error::Unavailable),
            }
        }
        Ok(disks)
    }

    /// Dalla più recente.
    pub fn copies(&self) -> Result<Vec<Saved>, Error> {
        let mut copies = Vec::new();
        for index in 0..u16::MAX {
            match self.ask(&Request::GetCopy(index))? {
                Reply::Copy(Some(copy)) => copies.push(copy),
                Reply::Copy(None) => break,
                _ => return Err(Error::Unavailable),
            }
        }
        Ok(copies)
    }

    /// Una cartella della copia letta con [`Request::Browse`], prima le cartelle e poi i file.
    pub fn items(&self, copy: CopyId, folder: &str) -> Result<Vec<Item>, Error> {
        let mut items = Vec::new();
        for index in 0..u16::MAX {
            match self.ask(&Request::GetItem(copy, index, folder))? {
                Reply::Item(Some(item)) => items.push(item),
                Reply::Item(None) => break,
                _ => return Err(Error::Unavailable),
            }
        }
        Ok(items)
    }

    pub fn recovery_key(&self) -> Result<Option<String>, Error> {
        match self.ask(&Request::GetRecoveryKey)? {
            Reply::RecoveryKey(key) => Ok(key),
            _ => Err(Error::Unavailable),
        }
    }

    /// Una richiesta senza altra risposta.
    pub fn perform(&self, request: &Request<'_>) -> Result<(), Error> {
        match self.ask(request)? {
            Reply::Accepted => Ok(()),
            _ => Err(Error::Unavailable),
        }
    }

    fn ask(&self, request: &Request<'_>) -> Result<Reply, Error> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data).ok_or(Error::Refused)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        self.0.send(&mut message, TIMEOUT)?;
        let mut data = [0; MAX_LENGTH];
        let received = self.0.receive(&mut data, TIMEOUT)?;
        let reply = Reply::decode(received.kind, &data[..received.length]);
        match reply.filter(|_| received.protocol == PROTOCOL) {
            Some(Reply::Busy) => Err(Error::Busy),
            Some(Reply::Refused) => Err(Error::Refused),
            reply => reply.ok_or(Error::Unavailable),
        }
    }
}

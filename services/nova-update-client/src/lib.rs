//! Accesso al servizio che installa nuove versioni del sistema.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_boot_slots::Version;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_update_protocol::{MAX_LENGTH, MEMORY, PROTOCOL};

pub use nova_update_protocol::{ADMINISTRATION, Refusal, Reply, Request, SERVICE, Versions};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(Refusal),
    /// Il servizio non è raggiungibile o non risponde in tempo.
    Call(CallError),
    /// La risposta non corrisponde alla richiesta, oppure i dati sono troppi.
    Protocol,
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

/// Canale verso il servizio, con i diritti di un solo ruolo.
#[derive(Debug)]
pub struct Updates(pub Channel);

impl Updates {
    pub fn versions(&self, timeout: Option<Duration>) -> Result<Versions, Error> {
        match self.ask(&Request::GetVersions, timeout)? {
            (Reply::Versions(versions), _) => Ok(versions),
            _ => Err(Error::Protocol),
        }
    }

    /// Canale di amministrazione, in cambio del biglietto rilasciato dal servizio di identità.
    pub fn administer(&self, ticket: [u8; 16], timeout: Option<Duration>) -> Result<Self, Error> {
        match self.ask(&Request::Administer(ticket), timeout)? {
            (Reply::Shared, Some(handle)) => Ok(Self(Channel(handle))),
            _ => Err(Error::Protocol),
        }
    }

    /// Un altro canale della sessione, per un suo programma.
    pub fn share(&self, timeout: Option<Duration>) -> Result<Self, Error> {
        match self.ask(&Request::Share, timeout)? {
            (Reply::Shared, Some(handle)) => Ok(Self(Channel(handle))),
            _ => Err(Error::Protocol),
        }
    }

    /// Prepara l'invio di un'immagine con un canale di amministrazione.
    pub fn installer(&self, timeout: Option<Duration>) -> Result<Installer<'_>, Error> {
        let (Reply::Memory, Some(handle)) = self.ask(&Request::Attach, timeout)? else {
            return Err(Error::Protocol);
        };
        let memory = SharedMemory(handle).map(true)?;
        if memory.length() != MEMORY {
            return Err(Error::Protocol);
        }
        Ok(Installer {
            updates: self,
            memory,
        })
    }

    /// Invia una richiesta la cui risposta attesa è [`Reply::Done`].
    pub fn perform(&self, request: &Request, timeout: Option<Duration>) -> Result<(), Error> {
        match self.ask(request, timeout)? {
            (Reply::Done, _) => Ok(()),
            _ => Err(Error::Protocol),
        }
    }

    pub fn ask(
        &self,
        request: &Request,
        timeout: Option<Duration>,
    ) -> Result<(Reply, Option<Handle>), Error> {
        self.send(request, timeout)?;
        self.receive(timeout)
    }

    pub fn send(&self, request: &Request, timeout: Option<Duration>) -> Result<(), Error> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        Ok(self.0.send(&mut message, timeout)?)
    }

    pub fn receive(&self, timeout: Option<Duration>) -> Result<(Reply, Option<Handle>), Error> {
        let mut data = [0; MAX_LENGTH];
        let received = self.0.receive(&mut data, timeout)?;
        let [handle, ..] = received.handles;
        let reply = Reply::decode(received.kind, &data[..received.length]);
        match reply.filter(|_| received.protocol == PROTOCOL) {
            Some(Reply::Refused(refusal)) => Err(Error::Refused(refusal)),
            Some(reply) => Ok((reply, handle)),
            None => Err(Error::Protocol),
        }
    }
}

/// Invio di un'immagine. Finché il canale resta aperto, nessun altro può inviarne.
#[derive(Debug)]
pub struct Installer<'a> {
    updates: &'a Updates,
    memory: Mapping,
}

impl Installer<'_> {
    /// Byte che si possono inviare alla volta.
    pub const CHUNK: usize = MEMORY;

    /// Comincia dall'intestazione dell'immagine. Restituisce la nuova versione.
    pub fn begin(&self, head: &[u8], timeout: Option<Duration>) -> Result<Version, Error> {
        let length = self.write(head)?;
        match self.updates.ask(&Request::Begin(length), timeout)? {
            (Reply::Version(version), _) => Ok(version),
            _ => Err(Error::Protocol),
        }
    }

    /// Invia la parte successiva del contenuto, al massimo [`Self::CHUNK`] byte.
    pub fn send(&self, data: &[u8], timeout: Option<Duration>) -> Result<(), Error> {
        let length = self.write(data)?;
        self.updates.perform(&Request::Receive(length), timeout)
    }

    fn write(&self, data: &[u8]) -> Result<u32, Error> {
        if data.len() > self.memory.length() {
            return Err(Error::Protocol);
        }
        self.memory.write(0, data);
        Ok(data.len() as u32)
    }
}

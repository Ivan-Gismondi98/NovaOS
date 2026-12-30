//! Accesso al servizio dei pacchetti.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_package_protocol::{MAX_LENGTH, MEMORY, PROTOCOL};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CallError, Rights};

pub use nova_package_protocol::{
    ADMINISTRATION, Application, Proposal, Refusal, Reply, Request, SERVICE,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(Refusal),
    /// Il servizio non è raggiungibile o non risponde in tempo.
    Call(CallError),
    /// La risposta non corrisponde alla richiesta, oppure la richiesta è troppo lunga.
    Protocol,
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

/// Canale verso il servizio, con i diritti di un solo ruolo.
#[derive(Debug)]
pub struct Packages(pub Channel);

impl Packages {
    /// Applicazione alla posizione indicata, `None` se sono finite.
    pub fn get(&self, index: u32, timeout: Option<Duration>) -> Result<Option<Application>, Error> {
        match self.ask(&Request::Get(index), timeout) {
            Ok((Reply::Application(application), _)) => Ok(Some(application)),
            Err(Error::Refused(Refusal::NotFound)) => Ok(None),
            Err(error) => Err(error),
            Ok(_) => Err(Error::Protocol),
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

    /// Riempie `memory`, che chi chiama può anche modificare, con i caratteri di un pacchetto. Dopo un errore il contenuto
    /// non vale.
    pub fn read_font(
        &self,
        name: &str,
        memory: &SharedMemory,
        timeout: Option<Duration>,
    ) -> Result<(), Error> {
        let rights = Rights::READ | Rights::WRITE | Rights::TRANSFER;
        let handle = memory.0.duplicate(rights)?;
        self.send_with(&Request::ReadFont(name), Some(handle), timeout)?;
        match self.receive(timeout)? {
            (Reply::Done, _) => Ok(()),
            _ => Err(Error::Protocol),
        }
    }

    /// Prepara l'installazione di un pacchetto con un canale di amministrazione.
    pub fn installer(&self, timeout: Option<Duration>) -> Result<Installer<'_>, Error> {
        let (Reply::Memory, Some(handle)) = self.ask(&Request::Attach, timeout)? else {
            return Err(Error::Protocol);
        };
        let memory = SharedMemory(handle).map(true)?;
        if memory.length() != MEMORY {
            return Err(Error::Protocol);
        }
        Ok(Installer {
            packages: self,
            memory,
        })
    }

    /// Invia una richiesta la cui risposta attesa è [`Reply::Done`].
    pub fn perform(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        match self.ask(request, timeout)? {
            (Reply::Done, _) => Ok(()),
            _ => Err(Error::Protocol),
        }
    }

    pub fn ask(
        &self,
        request: &Request<'_>,
        timeout: Option<Duration>,
    ) -> Result<(Reply, Option<Handle>), Error> {
        self.send(request, timeout)?;
        self.receive(timeout)
    }

    pub fn send(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        self.send_with(request, None, timeout)
    }

    fn send_with(
        &self,
        request: &Request<'_>,
        handle: Option<Handle>,
        timeout: Option<Duration>,
    ) -> Result<(), Error> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data).ok_or(Error::Protocol)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            handles: [handle, None, None, None],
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

/// Invio di un pacchetto. Finché il canale resta aperto, occupa uno dei pochi posti del servizio.
#[derive(Debug)]
pub struct Installer<'a> {
    packages: &'a Packages,
    memory: Mapping,
}

impl Installer<'_> {
    /// Byte che si possono inviare alla volta.
    pub const CHUNK: usize = MEMORY;

    /// Comincia dall'intestazione del pacchetto.
    pub fn begin(&self, head: &[u8], timeout: Option<Duration>) -> Result<Proposal, Error> {
        let length = self.write(head)?;
        match self.packages.ask(&Request::Begin(length), timeout)? {
            (Reply::Proposal(proposal), _) => Ok(proposal),
            _ => Err(Error::Protocol),
        }
    }

    /// Invia la parte successiva del contenuto, al massimo [`Self::CHUNK`] byte.
    pub fn send(&self, data: &[u8], timeout: Option<Duration>) -> Result<(), Error> {
        let length = self.write(data)?;
        self.packages.perform(&Request::Receive(length), timeout)
    }

    fn write(&self, data: &[u8]) -> Result<u32, Error> {
        if data.len() > self.memory.length() {
            return Err(Error::Protocol);
        }
        self.memory.write(0, data);
        Ok(data.len() as u32)
    }
}

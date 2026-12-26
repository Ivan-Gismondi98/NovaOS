//! Accesso al servizio dei segreti.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message};
use nova_secrets_protocol::{MAX_LENGTH, PROTOCOL};
use zeroize::{Zeroize, Zeroizing};

pub use nova_secrets_protocol::{
    Key, MAX_NAME, MAX_VALUE, Refusal, Reply, Request, SERVICE, State,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// Dati di una risposta, che si azzerano quando non servono più.
pub type Buffer = Zeroizing<[u8; MAX_LENGTH]>;

#[must_use]
pub fn buffer() -> Buffer {
    Zeroizing::new([0; MAX_LENGTH])
}

/// Canale verso il servizio, con i diritti di un solo ruolo.
#[derive(Debug)]
pub struct Secrets(pub Channel);

impl Secrets {
    /// Invia una richiesta e attende la risposta, con l'eventuale nuovo canale.
    pub fn ask<'b>(
        &self,
        request: &Request<'_>,
        buffer: &'b mut Buffer,
        timeout: Option<Duration>,
    ) -> Result<(Reply<'b>, Option<Self>), Error> {
        self.send(request, timeout)?;
        self.receive(buffer, timeout)
    }

    /// Come [`Self::ask`], quando la risposta attesa è [`Reply::Done`].
    pub fn perform(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        match self.ask(request, &mut buffer(), timeout)? {
            (Reply::Done, _) => Ok(()),
            _ => Err(Error::Protocol),
        }
    }

    pub fn state(&self, timeout: Option<Duration>) -> Result<State, Error> {
        match self.ask(&Request::Status, &mut buffer(), timeout)? {
            (Reply::State(state), _) => Ok(state),
            _ => Err(Error::Protocol),
        }
    }

    pub fn get(&self, name: &str, timeout: Option<Duration>) -> Result<Zeroizing<Vec<u8>>, Error> {
        match self.ask(&Request::Get(name), &mut buffer(), timeout)? {
            (Reply::Value(value), _) => Ok(Zeroizing::new(value.to_vec())),
            _ => Err(Error::Protocol),
        }
    }

    /// Nome del segreto alla posizione indicata.
    pub fn name(&self, index: u32, timeout: Option<Duration>) -> Result<String, Error> {
        match self.ask(&Request::GetName(index), &mut buffer(), timeout)? {
            (Reply::Name(name), _) => Ok(name.into()),
            _ => Err(Error::Protocol),
        }
    }

    /// Canale da consegnare a un'applicazione, con i soli segreti di quest'ultima. `request` è
    /// [`Request::ShareApplication`].
    pub fn share(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<Self, Error> {
        match self.ask(request, &mut buffer(), timeout)? {
            (Reply::Shared, Some(secrets)) => Ok(secrets),
            _ => Err(Error::Protocol),
        }
    }

    pub fn send(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        let mut data = buffer();
        let length = request.encode(&mut data).ok_or(Error::Protocol)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind: request.kind(),
            data: &data[..length],
            ..Message::default()
        };
        Ok(self.0.send(&mut message, timeout)?)
    }

    pub fn receive<'b>(
        &self,
        buffer: &'b mut Buffer,
        timeout: Option<Duration>,
    ) -> Result<(Reply<'b>, Option<Self>), Error> {
        buffer.zeroize();
        let received = self.0.receive(&mut **buffer, timeout)?;
        let [handle, ..] = received.handles;
        let reply = Reply::decode(received.kind, &buffer[..received.length]);
        match reply.filter(|_| received.protocol == PROTOCOL) {
            Some(Reply::Refused(refusal)) => Err(Error::Refused(refusal)),
            Some(reply) => Ok((reply, handle.map(|handle| Self(Channel(handle))))),
            None => Err(Error::Protocol),
        }
    }
}

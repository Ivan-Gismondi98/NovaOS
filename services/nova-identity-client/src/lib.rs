//! Accesso al servizio di identità.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message};

use nova_identity_protocol::{MAX_LENGTH, PROTOCOL};
pub use nova_identity_protocol::{Refusal, Reply, Request, Role, SERVICE, Ticket, User};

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

/// Canale verso il servizio, con i diritti di un solo ruolo.
#[derive(Debug)]
pub struct Identity(pub Channel);

impl Identity {
    /// Invia una richiesta e attende la risposta, con l'eventuale nuovo canale. Il controllo di una
    /// password dura apposta a lungo.
    pub fn ask(
        &self,
        request: &Request<'_>,
        timeout: Option<Duration>,
    ) -> Result<(Reply, Option<Self>), Error> {
        self.send(request, timeout)?;
        self.receive(timeout)
    }

    /// Come [`Self::ask`], quando la risposta attesa è [`Reply::Done`].
    pub fn perform(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        match self.ask(request, timeout)? {
            (Reply::Done, _) => Ok(()),
            _ => Err(Error::Protocol),
        }
    }

    pub fn send(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        let mut data = [0; MAX_LENGTH];
        let length = request.encode(&mut data).ok_or(Error::Protocol)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind: request.kind(),
            data: &data[..length],
            ..Message::default()
        };
        Ok(self.0.send(&mut message, timeout)?)
    }

    pub fn receive(&self, timeout: Option<Duration>) -> Result<(Reply, Option<Self>), Error> {
        let mut data = [0; MAX_LENGTH];
        let received = self.0.receive(&mut data, timeout)?;
        let [handle, ..] = received.handles;
        let reply = Reply::decode(received.kind, &data[..received.length]);
        match reply.filter(|_| received.protocol == PROTOCOL) {
            Some(Reply::Refused(refusal)) => Err(Error::Refused(refusal)),
            Some(reply) => Ok((reply, handle.map(|handle| Self(Channel(handle))))),
            None => Err(Error::Protocol),
        }
    }
}

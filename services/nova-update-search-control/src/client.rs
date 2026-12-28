//! Accesso al programma che cerca, da una finestra che non deve fermarsi.

use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};

use crate::{MAX_LENGTH, PROTOCOL, Reply, Request, State};

/// Il programma risponde sempre subito, anche mentre scarica.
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

/// Canale verso il programma che cerca.
#[derive(Debug)]
pub struct Search(pub Channel);

impl Search {
    pub fn state(&self) -> Result<State, Error> {
        match self.ask(&Request::GetState)? {
            (Reply::State(state), _) => Ok(state),
            _ => Err(Error::Unavailable),
        }
    }

    /// Un altro canale, per un programma della sessione.
    pub fn share(&self) -> Result<Self, Error> {
        match self.ask(&Request::Share)? {
            (Reply::Shared, Some(handle)) => Ok(Self(Channel(handle))),
            _ => Err(Error::Unavailable),
        }
    }

    /// Una richiesta senza altra risposta.
    pub fn perform(&self, request: &Request) -> Result<(), Error> {
        match self.ask(request)? {
            (Reply::Accepted, _) => Ok(()),
            _ => Err(Error::Unavailable),
        }
    }

    fn ask(&self, request: &Request) -> Result<(Reply, Option<Handle>), Error> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        self.0.send(&mut message, TIMEOUT)?;
        let mut data = [0; MAX_LENGTH];
        let received = self.0.receive(&mut data, TIMEOUT)?;
        let [handle, ..] = received.handles;
        let reply = Reply::decode(received.kind, &data[..received.length]);
        match reply.filter(|_| received.protocol == PROTOCOL) {
            Some(Reply::Busy) => Err(Error::Busy),
            Some(Reply::Refused) => Err(Error::Refused),
            Some(reply) => Ok((reply, handle)),
            None => Err(Error::Unavailable),
        }
    }
}

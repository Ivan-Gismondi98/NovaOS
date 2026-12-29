//! Accesso al servizio che regola data e ora.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_clock_protocol::{MAX_LENGTH, PROTOCOL};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle, Message};

pub use nova_clock_protocol::{ADMINISTRATION, DATES, Refusal, Reply, Request, SERVICE, network};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(Refusal),
    /// Il servizio non è raggiungibile o non risponde in tempo.
    Call(CallError),
    /// La risposta non corrisponde alla richiesta.
    Protocol,
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

/// Canale verso il servizio, con i diritti di un solo ruolo.
#[derive(Debug)]
pub struct Clock(pub Channel);

impl Clock {
    /// Secondi aggiunti alla data dell'orologio del computer.
    pub fn correction(&self, timeout: Option<Duration>) -> Result<i64, Error> {
        match self.ask(&Request::GetCorrection, timeout)? {
            (Reply::Correction(seconds), _) => Ok(seconds),
            _ => Err(Error::Protocol),
        }
    }

    /// I server da cui viene la data, e com'è andata l'ultima volta.
    pub fn network(&self, timeout: Option<Duration>) -> Result<network::State, Error> {
        match self.ask(&Request::GetNetwork, timeout)? {
            (Reply::Network(state), _) => Ok(state),
            _ => Err(Error::Protocol),
        }
    }

    /// Evento segnalato quando cambiano i server. Solo per [`network::FOLLOWER`].
    pub fn follow(&self, timeout: Option<Duration>) -> Result<Event, Error> {
        match self.ask(&Request::Follow, timeout)? {
            (Reply::Watching, Some(handle)) => Ok(Event(handle)),
            _ => Err(Error::Protocol),
        }
    }

    /// Un altro canale per la stessa sessione.
    pub fn share(&self, timeout: Option<Duration>) -> Result<Self, Error> {
        self.open(&Request::OpenSession, timeout)
    }

    /// Canale di amministrazione, in cambio del biglietto rilasciato dal servizio di identità.
    pub fn administer(&self, ticket: [u8; 16], timeout: Option<Duration>) -> Result<Self, Error> {
        self.open(&Request::Administer(ticket), timeout)
    }

    fn open(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<Self, Error> {
        match self.ask(request, timeout)? {
            (Reply::Shared, Some(handle)) => Ok(Self(Channel(handle))),
            _ => Err(Error::Protocol),
        }
    }

    /// Invia una richiesta la cui risposta attesa è [`Reply::Done`].
    pub fn perform(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        match self.ask(request, timeout)? {
            (Reply::Done, _) => Ok(()),
            _ => Err(Error::Protocol),
        }
    }

    fn ask(
        &self,
        request: &Request<'_>,
        timeout: Option<Duration>,
    ) -> Result<(Reply, Option<Handle>), Error> {
        self.send(request, timeout)?;
        self.receive(timeout)
    }

    pub fn send(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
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

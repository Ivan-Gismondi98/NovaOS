//! Accesso al servizio dei permessi.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_permissions::{MAX_LENGTH, PROTOCOL};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message};

pub use nova_permissions::{
    Application, Choice, Evaluation, Owner, Profile, Refusal, Reply, Request, Resource, Resources,
    SERVICE, SavedChoice, firewall,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(Refusal),
    /// Il servizio non è raggiungibile o non risponde in tempo.
    Call(CallError),
    /// La risposta non corrisponde alla richiesta, oppure il nome è troppo lungo.
    Protocol,
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

/// Canale verso il servizio, con i diritti di un solo ruolo.
#[derive(Debug)]
pub struct Permissions(pub Channel);

impl Permissions {
    /// Invia una richiesta e attende la risposta, con l'eventuale nuovo canale.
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

    /// Chiede che cosa può usare un'applicazione che ha dichiarato queste risorse.
    pub fn evaluate(
        &self,
        application: Application<'_>,
        declared: Resources,
        timeout: Option<Duration>,
    ) -> Result<Evaluation, Error> {
        match self.ask(&Request::Evaluate(application, declared), timeout)? {
            (Reply::Evaluation(evaluation), _) => Ok(evaluation),
            _ => Err(Error::Protocol),
        }
    }

    /// Chiede un canale da consegnare a chi mostra il firewall. Resta valido anche dopo la fine di questo.
    pub fn share_firewall(&self, timeout: Option<Duration>) -> Result<Self, Error> {
        match self.ask(&Request::ShareFirewall, timeout)? {
            (Reply::Firewall, Some(firewall)) => Ok(firewall),
            _ => Err(Error::Protocol),
        }
    }

    /// Chiede un canale che riceve un messaggio vuoto a ogni modifica del firewall.
    pub fn watch(&self, timeout: Option<Duration>) -> Result<Channel, Error> {
        match self.ask(&Request::Watch, timeout)? {
            (Reply::Watching, Some(Self(channel))) => Ok(channel),
            _ => Err(Error::Protocol),
        }
    }

    pub fn send(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data).ok_or(Error::Protocol)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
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

//! Accesso dei programmi ai suoni di sistema.
//!
//! Un programma segnala un evento; il servizio decide se si sente, secondo le scelte dell'utente.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message};
use nova_system_sounds::protocol::{PROTOCOL, Reply, Request};

pub use nova_system_sounds::protocol::{Outcome, Refusal, SERVICE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Il servizio ha rifiutato la richiesta.
    Refused(Refusal),
    /// Il servizio non risponde, non rispetta il protocollo oppure non c'è più.
    Unavailable,
}

/// Servizio dei suoni di sistema.
#[derive(Debug)]
pub struct SystemSounds(pub Channel);

impl SystemSounds {
    /// Segnala un evento e attende che il suono inizi, non che finisca.
    pub fn play(&self, id: &str, timeout: Option<Duration>) -> Result<Outcome, Error> {
        self.send(Request::Play(id), timeout)
            .and_then(|()| self.receive(timeout))
            .map_err(|_| Error::Unavailable)
            .and_then(|(reply, _)| match reply? {
                Reply::Outcome(outcome) => Ok(outcome),
                _ => Err(Error::Unavailable),
            })
    }

    /// Chiede un canale da consegnare a un altro programma. La risposta arriva con
    /// [`Self::receive_share`].
    pub fn request_share(&self, timeout: Option<Duration>) -> Result<(), CallError> {
        self.send(Request::Share, timeout)
    }

    /// L'errore esterno riguarda il canale verso il servizio.
    pub fn receive_share(
        &self,
        timeout: Option<Duration>,
    ) -> Result<Result<Self, Error>, CallError> {
        let (reply, channel) = self.receive(timeout)?;
        Ok(reply.and_then(|reply| match (reply, channel) {
            (Reply::Shared, Some(channel)) => Ok(Self(channel)),
            _ => Err(Error::Unavailable),
        }))
    }

    fn send(&self, request: Request<'_>, timeout: Option<Duration>) -> Result<(), CallError> {
        let (kind, data) = request.encode();
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        self.0.send(&mut message, timeout)
    }

    fn receive(
        &self,
        timeout: Option<Duration>,
    ) -> Result<(Result<Reply, Error>, Option<Channel>), CallError> {
        let mut data = [0; 8];
        let received = self.0.receive(&mut data, timeout)?;
        let reply = Reply::decode(received.kind, &data[..received.length]);
        let reply = match reply.filter(|_| received.protocol == PROTOCOL) {
            Some(Reply::Refused(refusal)) => Err(Error::Refused(refusal)),
            reply => reply.ok_or(Error::Unavailable),
        };
        let [channel, ..] = received.handles;
        Ok((reply, channel.map(Channel)))
    }
}

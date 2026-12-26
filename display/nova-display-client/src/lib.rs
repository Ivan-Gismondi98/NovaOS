//! Accesso dei programmi al servizio grafico.
//!
//! [`Display`] è il canale di un programma e [`Window`] una sua finestra. [`Control`] appartiene a chi
//! avvia i programmi e crea i canali da consegnare loro.

#![no_std]
#![forbid(unsafe_code)]

mod window;

use core::time::Duration;

use nova_display_protocol::control::{self, reply};
use nova_display_protocol::{EVENTS, Event, MAX_REQUEST_LENGTH, PROTOCOL, Request, decode_events};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};

pub use nova_display_protocol::control::Access;
pub use nova_display_protocol::{
    Area, Button, Configuration, Cursor, EventKind, Image, Modifiers, Phase, Point, SERVICE, Scale,
    Size, Title, WindowId,
};
pub use window::Window;

/// Un servizio bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
/// Byte di un messaggio di eventi, al massimo.
pub const EVENTS_LENGTH: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Il servizio non c'è più, oppure ha chiuso il canale dopo una richiesta errata: le finestre sono perse.
    Closed,
    TimedOut,
    /// Troppi canali aperti.
    Full,
    /// Memoria esaurita.
    Memory,
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        match error {
            CallError::TimedOut => Self::TimedOut,
            _ => Self::Closed,
        }
    }
}

/// Canale di un programma verso il servizio grafico.
#[derive(Debug)]
pub struct Display(pub Channel);

impl Display {
    /// Invia una richiesta. `memory` accompagna solo [`Request::Attach`].
    pub fn send(&self, request: &Request, memory: Option<Handle>) -> Result<(), Error> {
        let mut data = [0; MAX_REQUEST_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            handles: [memory, None, None, None],
        };
        Ok(self.0.send(&mut message, TIMEOUT)?)
    }

    /// Attende i prossimi eventi, che riguardano tutte le finestre del programma.
    pub fn receive<'a>(
        &self,
        buffer: &'a mut [u8; EVENTS_LENGTH],
        timeout: Option<Duration>,
    ) -> Result<impl Iterator<Item = Event> + use<'a>, Error> {
        let received = self.0.receive(buffer, timeout)?;
        if (received.protocol, received.kind) != (PROTOCOL, EVENTS) {
            return Err(Error::Closed);
        }
        let events = decode_events(&buffer[..received.length]).ok_or(Error::Closed)?;
        // Quelli di una versione più recente si tralasciano.
        Ok(events.flatten())
    }
}

/// Canale di chi avvia i programmi.
#[derive(Debug)]
pub struct Control(pub Channel);

impl Control {
    /// Chiede un canale da consegnare a un altro programma.
    pub fn share(&self, access: Access) -> Result<Channel, Error> {
        self.request_share(access, TIMEOUT)?;
        self.receive_share(TIMEOUT)?
    }

    /// Prima metà di [`Self::share`], per chi intanto deve attendere anche altro.
    pub fn request_share(
        &self,
        access: Access,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        let mut message = Message {
            protocol: control::PROTOCOL,
            kind: access.kind(),
            ..Message::default()
        };
        self.0.send(&mut message, timeout)
    }

    /// Seconda metà di [`Self::share`]. L'errore esterno riguarda il canale verso il servizio.
    pub fn receive_share(
        &self,
        timeout: Option<Duration>,
    ) -> Result<Result<Channel, Error>, CallError> {
        let received = self.0.receive(&mut [], timeout)?;
        let [channel, ..] = received.handles;
        Ok(match (received.protocol, received.kind, channel) {
            (control::PROTOCOL, reply::SHARED, Some(channel)) => Ok(Channel(channel)),
            (control::PROTOCOL, reply::FULL, _) => Err(Error::Full),
            _ => Err(Error::Closed),
        })
    }
}

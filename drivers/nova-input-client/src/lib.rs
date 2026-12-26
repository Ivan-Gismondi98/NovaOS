//! Tastiere, mouse e schermi tattili raggiunti tramite il loro driver.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_input::{DESCRIBE, Description, Event, MAX_EVENTS, OPEN, PROTOCOL, READ, reply};
use nova_rt::ipc::{self, Channel, Handle, Message};

/// Un driver bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    /// Gli eventi sono di un altro client.
    Busy,
    /// Il driver ha rifiutato la richiesta.
    Refused,
    /// Il driver non c'è più, per esempio perché il dispositivo è stato scollegato: serve un nuovo
    /// collegamento.
    Closed,
}

/// Eventi letti insieme, dal più vecchio.
pub struct Events {
    data: [u8; MAX_EVENTS * Event::LENGTH],
    count: usize,
    next: usize,
}

impl Events {
    /// Possono essercene altri da leggere subito.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.count == MAX_EVENTS
    }
}

impl Iterator for Events {
    type Item = Event;

    fn next(&mut self) -> Option<Event> {
        let (events, _) = self.data.as_chunks();
        let event = events[..self.count].get(self.next)?;
        self.next += 1;
        // Già controllati alla lettura.
        Event::decode(event)
    }
}

/// Canale verso il driver di un dispositivo.
pub struct Input(Channel);

impl Input {
    #[must_use]
    pub fn new(channel: Channel) -> Self {
        Self(channel)
    }

    /// Canale su cui il driver avvisa quando termina, chiudendolo.
    #[must_use]
    pub fn channel(&self) -> &Channel {
        &self.0
    }

    /// Restituisce il canale, che da [`Self::describe`] in poi vale solo per l'input.
    #[must_use]
    pub fn into_channel(self) -> Channel {
        self.0
    }

    pub fn describe(&self) -> Result<Description, InputError> {
        let mut answer = [0; Description::LENGTH];
        let (length, _) = self.ask(DESCRIBE, reply::DESCRIPTION, &mut answer)?;
        Description::decode(&answer[..length]).ok_or(InputError::Closed)
    }

    /// Ottiene gli eventi da questo momento, finché il canale resta aperto. Restituisce l'evento del sistema
    /// segnalato quando ce ne sono da leggere.
    pub fn open(&self) -> Result<ipc::Event, InputError> {
        let (_, event) = self.ask(OPEN, reply::OPENED, &mut [])?;
        event.map(ipc::Event).ok_or(InputError::Closed)
    }

    /// Legge gli eventi già avvenuti, senza attenderne altri.
    pub fn read(&self) -> Result<Events, InputError> {
        let mut data = [0; MAX_EVENTS * Event::LENGTH];
        let (length, _) = self.ask(READ, reply::EVENTS, &mut data)?;
        let (events, rest) = data[..length].as_chunks();
        if !rest.is_empty() || events.iter().any(|event| Event::decode(event).is_none()) {
            return Err(InputError::Closed);
        }
        let count = events.len();
        Ok(Events {
            data,
            count,
            next: 0,
        })
    }

    /// Restituisce la lunghezza dei dati e il primo handle della risposta.
    fn ask(
        &self,
        kind: u32,
        expected: u32,
        answer: &mut [u8],
    ) -> Result<(usize, Option<Handle>), InputError> {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            ..Message::default()
        };
        let received = self
            .0
            .send(&mut message, TIMEOUT)
            .and_then(|()| self.0.receive(answer, TIMEOUT))
            .map_err(|_| InputError::Closed)?;
        let [first, ..] = received.handles;
        match (received.protocol, received.kind) {
            (PROTOCOL, kind) if kind == expected => Ok((received.length, first)),
            (PROTOCOL, reply::BUSY) => Err(InputError::Busy),
            (PROTOCOL, reply::REFUSED) => Err(InputError::Refused),
            _ => Err(InputError::Closed),
        }
    }
}

//! Accesso dei programmi al servizio di rete.

#![no_std]
#![forbid(unsafe_code)]

use core::net::SocketAddrV4;
use core::time::Duration;

use nova_net_protocol::stream::{self, Broken, Direction, Memory, Receiver, Sender, State, Wish};
use nova_net_protocol::{MAX_LENGTH, PROTOCOL, Request, reply};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Message, Received};
use nova_rt::memory::{Mapping, SharedMemory};

pub use nova_net_protocol::{Refusal, SERVICE, Status};

/// Un servizio bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Memoria condivisa di una connessione, usata anche dal servizio.
pub struct Shared(pub Mapping);

impl Memory for Shared {
    fn load(&self, offset: usize) -> u32 {
        self.0.load(offset)
    }

    fn store(&self, offset: usize, value: u32) {
        self.0.store(offset, value);
    }

    fn read(&self, offset: usize, target: &mut [u8]) {
        self.0.read(offset, target);
    }

    fn write(&self, offset: usize, source: &[u8]) {
        self.0.write(offset, source);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Il servizio ha rifiutato la richiesta.
    Refused(Refusal),
    /// Il servizio non risponde, non rispetta il protocollo oppure non c'è più.
    Unavailable,
    /// L'altra parte ha rifiutato la connessione, l'ha interrotta o non risponde.
    Closed,
    TimedOut,
}

impl From<Broken> for Error {
    fn from(_: Broken) -> Self {
        Self::Unavailable
    }
}

/// Servizio di rete.
#[derive(Debug)]
pub struct Network(pub Channel);

impl Network {
    pub fn status(&self) -> Result<Status, Error> {
        let mut answer = [0; MAX_LENGTH];
        let received = self.ask(Request::Status, &mut answer)?;
        Status::decode(&answer[..received.length])
            .filter(|_| received.kind == reply::STATUS)
            .ok_or(Error::Unavailable)
    }

    /// Chiede un canale da consegnare a un altro programma. Resta valido anche dopo la fine di questo.
    pub fn share(&self) -> Result<Self, Error> {
        self.request_share(TIMEOUT)
            .and_then(|()| self.receive_share(TIMEOUT))
            .unwrap_or(Err(Error::Unavailable))
    }

    /// Prima metà di [`Self::share`], per chi intanto deve attendere anche altro.
    pub fn request_share(&self, timeout: Option<Duration>) -> Result<(), CallError> {
        self.send(Request::Share, timeout)
    }

    /// Seconda metà di [`Self::share`]. L'errore esterno riguarda il canale verso il servizio.
    pub fn receive_share(
        &self,
        timeout: Option<Duration>,
    ) -> Result<Result<Self, Error>, CallError> {
        let received = self.0.receive(&mut [0; MAX_LENGTH], timeout)?;
        Ok(match (received.protocol, received.kind, received.handles) {
            (PROTOCOL, reply::SHARED, [Some(channel), None, None, None]) => {
                Ok(Self(Channel(channel)))
            }
            (PROTOCOL, reply::SHARED, _) => Err(Error::Refused(Refusal::Full)),
            _ => Err(Error::Unavailable),
        })
    }

    /// Apre una connessione TCP e attende che sia pronta.
    pub fn connect(
        &self,
        remote: SocketAddrV4,
        timeout: Option<Duration>,
    ) -> Result<Stream, Error> {
        let mut answer = [0; MAX_LENGTH];
        let received = self.ask(Request::Connect(remote), &mut answer)?;
        let mut stream = match (received.kind, received.handles) {
            (reply::OPENED, [Some(memory), Some(other), Some(channel), None]) => {
                let memory = SharedMemory(memory)
                    .map(true)
                    .ok()
                    .filter(|memory| memory.length() == stream::LENGTH)
                    .ok_or(Error::Unavailable)?;
                Stream {
                    memory: Shared(memory),
                    outgoing: Sender::new(Direction::Outgoing),
                    incoming: Receiver::new(Direction::Incoming),
                    other: Event(other),
                    channel: Channel(channel),
                }
            }
            (reply::REFUSED, _) => {
                let refusal = Refusal::decode(&answer[..received.length]);
                return Err(refusal.map_or(Error::Unavailable, Error::Refused));
            }
            _ => return Err(Error::Unavailable),
        };
        stream.wait_until(timeout, |stream| match stream::state(&stream.memory)? {
            State::Connecting => Ok(None),
            State::Closed => Err(Error::Closed),
            _ => Ok(Some(())),
        })?;
        Ok(stream)
    }

    fn send(&self, request: Request, timeout: Option<Duration>) -> Result<(), CallError> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        self.0.send(&mut message, timeout)
    }

    fn ask(&self, request: Request, answer: &mut [u8; MAX_LENGTH]) -> Result<Received, Error> {
        self.send(request, TIMEOUT)
            .and_then(|()| self.0.receive(answer, TIMEOUT))
            .ok()
            .filter(|received| received.protocol == PROTOCOL)
            .ok_or(Error::Unavailable)
    }
}

/// Connessione TCP. Alla fine il servizio invia i dati rimasti e la chiude. Si chiude anche insieme al
/// [`Network`] che l'ha aperta.
pub struct Stream {
    memory: Shared,
    outgoing: Sender,
    incoming: Receiver,
    /// Sveglia il servizio.
    other: Event,
    /// Riceve un messaggio vuoto a ogni novità.
    channel: Channel,
}

impl Stream {
    /// Invia dati, attendendo se non c'è posto, e ne restituisce la quantità accettata, mai zero se
    /// `data` non è vuoto.
    pub fn send(&mut self, data: &[u8], timeout: Option<Duration>) -> Result<usize, Error> {
        if data.is_empty() {
            return Ok(0);
        }
        self.wait_until(timeout, |stream| {
            if matches!(
                stream::state(&stream.memory)?,
                State::Finished | State::Closed
            ) {
                return Err(Error::Closed);
            }
            let count = stream.outgoing.push(&stream.memory, data)?;
            if stream.outgoing.take_signal() {
                stream.notify()?;
            }
            Ok((count > 0).then_some(count))
        })
    }

    /// Riceve dati, attendendo se non ce ne sono, e ne restituisce la quantità. Zero indica che l'altra
    /// parte ha concluso l'invio, o che `target` è vuoto.
    pub fn receive(
        &mut self,
        target: &mut [u8],
        timeout: Option<Duration>,
    ) -> Result<usize, Error> {
        if target.is_empty() {
            return Ok(0);
        }
        self.wait_until(timeout, |stream| {
            // Lo stato va letto prima dei dati, che lo precedono.
            let state = stream::state(&stream.memory)?;
            let count = stream.incoming.peek(&stream.memory, target)?;
            if count > 0 {
                stream.incoming.advance(&stream.memory, count);
                if stream.incoming.take_signal() {
                    stream.notify()?;
                }
                return Ok(Some(count));
            }
            match state {
                State::Connecting | State::Open => Ok(None),
                State::Ended | State::Finished => Ok(Some(0)),
                State::Closed => Err(Error::Closed),
            }
        })
    }

    /// Conclude l'invio: l'altra parte riceve i dati rimasti e poi la fine. Si può ancora ricevere, ma
    /// non più inviare.
    pub fn finish(&mut self) -> Result<(), Error> {
        stream::set_wish(&self.memory, Wish::Finish);
        self.notify()
    }

    fn notify(&self) -> Result<(), Error> {
        self.other.signal().map_err(|_| Error::Unavailable)
    }

    /// Ripete `action` a ogni novità finché non restituisce un valore.
    fn wait_until<T>(
        &mut self,
        timeout: Option<Duration>,
        mut action: impl FnMut(&mut Self) -> Result<Option<T>, Error>,
    ) -> Result<T, Error> {
        let end = timeout.map(|timeout| nova_rt::now().saturating_add(timeout));
        loop {
            if let Some(value) = action(self)? {
                return Ok(value);
            }
            let left = end.map(|end| end.saturating_sub(nova_rt::now()));
            match self.channel.receive(&mut [], left) {
                Ok(_) => {}
                Err(CallError::TimedOut) => return Err(Error::TimedOut),
                // Il servizio può averne scritto il motivo prima di lasciare la connessione.
                Err(_) => return action(self)?.ok_or(Error::Unavailable),
            }
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        stream::set_wish(&self.memory, Wish::Close);
        // Se il servizio non c'è più la connessione è già chiusa.
        let _ = self.notify();
    }
}

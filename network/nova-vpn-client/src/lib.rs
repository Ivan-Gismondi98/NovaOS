//! Accesso dei programmi al servizio della VPN.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::SharedMemory;
use nova_vpn_protocol::{MAX_LENGTH, PROTOCOL};

pub use nova_vpn_protocol::{Failure, MAX_CONFIGURATION, Phase, Reply, Request, SERVICE, State};

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Un servizio bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
/// Unica richiesta di [`Door`].
const OPEN: u32 = 0x100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(Failure),
    /// La configurazione è errata, alla riga indicata se riguarda una sola.
    Invalid(Option<u32>),
    /// Il servizio non risponde o non c'è più.
    Unavailable,
}

/// Servizio della VPN.
#[derive(Debug)]
pub struct Vpn(pub Channel);

impl Vpn {
    /// Consegna una configurazione, nella forma di `wg-quick`. Non inizia nessun collegamento. Il testo contiene la
    /// chiave segreta: la copia fatta qui viene azzerata, l'originale spetta a chi lo ha letto.
    pub fn prepare(&self, configuration: &[u8]) -> Result<(), Error> {
        const EMPTY: [u8; 4096] = [0; 4096];
        if configuration.len() > MAX_CONFIGURATION {
            return Err(Error::Invalid(None));
        }
        let memory = SharedMemory::new(MAX_CONFIGURATION).map_err(|_| Error::Unavailable)?;
        let mapping = memory.map(true).map_err(|_| Error::Unavailable)?;
        mapping.write(0, configuration);
        let reply = self.ask(Request::Prepare(configuration.len() as u32), Some(memory.0));
        for start in (0..mapping.length()).step_by(EMPTY.len()) {
            mapping.write(start, &EMPTY);
        }
        done(reply?)
    }

    /// Inizia il collegamento. L'esito si legge con [`Self::state`].
    pub fn connect(&self) -> Result<(), Error> {
        done(self.ask(Request::Connect, None)?)
    }

    /// Conclude il collegamento, dimentica configurazione e chiavi e riapre la rete.
    pub fn disconnect(&self) -> Result<(), Error> {
        done(self.ask(Request::Disconnect, None)?)
    }

    pub fn state(&self) -> Result<State, Error> {
        match self.ask(Request::State, None)? {
            Reply::State(state) => Ok(state),
            other => Err(error(other)),
        }
    }

    /// Prima metà di una richiesta senza altri dati, per chi intanto deve attendere anche altro.
    pub fn send(&self, request: Request, timeout: Option<Duration>) -> Result<(), CallError> {
        self.send_with(request, None, timeout)
    }

    /// Seconda metà di [`Self::send`]: la risposta, e il canale chiesto con [`Request::Share`].
    pub fn receive(
        &self,
        timeout: Option<Duration>,
    ) -> Result<Result<(Reply, Option<Self>), Error>, CallError> {
        let mut data = [0; MAX_LENGTH];
        let received = self.0.receive(&mut data, timeout)?;
        let [channel, ..] = received.handles;
        let reply = Reply::decode(received.kind, &data[..received.length]);
        let reply = reply.filter(|_| received.protocol == PROTOCOL);
        Ok(reply
            .map(|reply| (reply, channel.map(|channel| Self(Channel(channel)))))
            .ok_or(Error::Unavailable))
    }

    fn send_with(
        &self,
        request: Request,
        handle: Option<Handle>,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        let (kind, data, length) = request.encode();
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            handles: [handle, None, None, None],
        };
        self.0.send(&mut message, timeout)
    }

    fn ask(&self, request: Request, handle: Option<Handle>) -> Result<Reply, Error> {
        self.send_with(request, handle, TIMEOUT)
            .and_then(|()| self.receive(TIMEOUT))
            .unwrap_or(Err(Error::Unavailable))
            .map(|(reply, _)| reply)
    }
}

fn done(reply: Reply) -> Result<(), Error> {
    match reply {
        Reply::Done => Ok(()),
        other => Err(error(other)),
    }
}

/// Errore indicato da una risposta che non è quella attesa.
fn error(reply: Reply) -> Error {
    match reply {
        Reply::Refused(failure) => Error::Refused(failure),
        Reply::Invalid(line) => Error::Invalid((line > 0).then_some(line)),
        _ => Error::Unavailable,
    }
}

/// Ingresso con cui una sessione raggiunge il servizio. Il servizio occupa memoria solo da quando qualcuno lo usa, e
/// dopo un'interruzione se ne può chiedere un altro canale.
#[derive(Debug)]
pub struct Door(pub Channel);

impl Door {
    pub fn open(&self) -> Result<Vpn, Error> {
        let mut message = Message {
            protocol: PROTOCOL,
            kind: OPEN,
            ..Message::default()
        };
        self.0
            .send(&mut message, TIMEOUT)
            .and_then(|()| self.0.receive(&mut [], TIMEOUT))
            .ok()
            .and_then(|received| {
                let [channel, ..] = received.handles;
                channel.filter(|_| (received.protocol, received.kind) == (PROTOCOL, OPEN))
            })
            .map(|channel| Vpn(Channel(channel)))
            .ok_or(Error::Unavailable)
    }
}

/// Risponde a una richiesta di [`Door::open`] già arrivata, con ciò che restituisce `open`. Falso se l'ingresso non
/// serve più: il programma lo ha chiuso o non segue il protocollo.
pub fn answer_door(door: &Channel, open: impl FnOnce() -> Option<Vpn>) -> bool {
    match door.receive(&mut [], NOW) {
        Err(CallError::TimedOut) => return true,
        Ok(received) if (received.protocol, received.kind) == (PROTOCOL, OPEN) => {}
        _ => return false,
    }
    let mut message = Message {
        protocol: PROTOCOL,
        kind: OPEN,
        data: &[],
        handles: [open().map(|vpn| vpn.0.0), None, None, None],
    };
    door.send(&mut message, NOW).is_ok()
}

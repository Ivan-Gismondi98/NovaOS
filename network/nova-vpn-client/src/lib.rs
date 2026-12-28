//! Accesso dei programmi al servizio della VPN.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec;
use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::SharedMemory;
use nova_vpn_protocol::{MAX_LENGTH, PROTOCOL};

pub use nova_vpn_protocol::{
    Failure, MAX_CONFIGURATION, MAX_NAME, Phase, Reply, Request, SERVICE, State, Summary, TICKET,
    is_valid_name,
};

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

/// Una VPN conservata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u32,
    pub name: String,
}

impl Vpn {
    /// Fa leggere al servizio una configurazione, nella forma di `wg-quick`, e ne restituisce il riassunto da mostrare.
    /// Non conserva nulla e non inizia nessun collegamento. Il testo contiene la chiave segreta: la copia fatta qui
    /// viene azzerata, l'originale spetta a chi lo ha letto.
    pub fn prepare(&self, configuration: &[u8]) -> Result<Summary, Error> {
        if configuration.len() > MAX_CONFIGURATION {
            return Err(Error::Invalid(None));
        }
        self.describe_with(
            Request::Prepare(configuration.len() as u32),
            Some(configuration),
        )
    }

    /// Conserva l'ultima configurazione letta con [`Self::prepare`] su questo canale. `ticket` viene dal servizio di
    /// identità, con `AuthorizeVpn`.
    pub fn add(&self, ticket: [u8; TICKET], name: &str) -> Result<u32, Error> {
        self.ask(&Request::Add { ticket, name }, None, |reply| match reply {
            Reply::Entry(id, _) => Ok(id),
            other => Err(error(other)),
        })
    }

    /// Riassunto di una VPN conservata.
    pub fn describe(&self, id: u32) -> Result<Summary, Error> {
        self.describe_with(Request::Describe(id), None)
    }

    /// La VPN alla posizione indicata, o `None` se sono finite.
    pub fn entry(&self, index: u32) -> Result<Option<Entry>, Error> {
        self.ask(&Request::GetEntry(index), None, |reply| match reply {
            Reply::Entry(id, name) => Ok(Some(Entry {
                id,
                name: name.to_string(),
            })),
            Reply::Refused(Failure::NotFound) => Ok(None),
            other => Err(error(other)),
        })
    }

    /// Elimina una VPN e le sue chiavi.
    pub fn remove(&self, id: u32) -> Result<(), Error> {
        self.perform(&Request::Remove(id))
    }

    /// Inizia il collegamento. L'esito si legge con [`Self::state`].
    pub fn connect(&self, id: u32) -> Result<(), Error> {
        self.perform(&Request::Connect(id))
    }

    /// Conclude il collegamento, azzera le chiavi in memoria e riapre la rete.
    pub fn disconnect(&self) -> Result<(), Error> {
        self.perform(&Request::Disconnect)
    }

    pub fn state(&self) -> Result<State, Error> {
        self.ask(&Request::State, None, |reply| match reply {
            Reply::State(state) => Ok(state),
            other => Err(error(other)),
        })
    }

    /// Prima metà di una richiesta di chi avvia il sistema, che intanto deve attendere anche altro.
    pub fn send(
        &self,
        request: &Request<'_>,
        handle: Option<Handle>,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        let mut data = [0; MAX_LENGTH];
        let length = request.encode(&mut data).ok_or(CallError::Argument)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind: request.kind(),
            data: &data[..length],
            handles: [handle, None, None, None],
        };
        self.0.send(&mut message, timeout)
    }

    /// Seconda metà di [`Self::send`]: il canale chiesto, se la risposta ne prevede uno.
    pub fn receive(
        &self,
        timeout: Option<Duration>,
    ) -> Result<Result<Option<Self>, Error>, CallError> {
        self.receive_with(timeout, |reply, channel| match reply {
            Reply::Shared => Ok(channel),
            Reply::Done => Ok(None),
            other => Err(error(other)),
        })
    }

    fn receive_with<T>(
        &self,
        timeout: Option<Duration>,
        read: impl FnOnce(Reply<'_>, Option<Self>) -> Result<T, Error>,
    ) -> Result<Result<T, Error>, CallError> {
        let mut data = [0; MAX_LENGTH];
        let received = self.0.receive(&mut data, timeout)?;
        let [channel, ..] = received.handles;
        let reply = Reply::decode(received.kind, &data[..received.length]);
        let reply = reply.filter(|_| received.protocol == PROTOCOL);
        Ok(match reply {
            Some(reply) => read(reply, channel.map(|channel| Self(Channel(channel)))),
            None => Err(Error::Unavailable),
        })
    }

    fn ask<T>(
        &self,
        request: &Request<'_>,
        handle: Option<Handle>,
        read: impl FnOnce(Reply<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.send(request, handle, TIMEOUT)
            .and_then(|()| self.receive_with(TIMEOUT, |reply, _| read(reply)))
            .unwrap_or(Err(Error::Unavailable))
    }

    fn perform(&self, request: &Request<'_>) -> Result<(), Error> {
        self.ask(request, None, |reply| match reply {
            Reply::Done => Ok(()),
            other => Err(error(other)),
        })
    }

    /// Consegna una memoria condivisa, con `content`, e legge il riassunto che il servizio vi ha scritto.
    fn describe_with(
        &self,
        request: Request<'_>,
        content: Option<&[u8]>,
    ) -> Result<Summary, Error> {
        const EMPTY: [u8; 4096] = [0; 4096];
        let memory = SharedMemory::new(MAX_CONFIGURATION).map_err(|_| Error::Unavailable)?;
        let mapping = memory.map(true).map_err(|_| Error::Unavailable)?;
        if let Some(content) = content {
            mapping.write(0, content);
        }
        let result = self.ask(&request, Some(memory.0), |reply| match reply {
            Reply::Described(length) => {
                let mut text = vec![0; length as usize];
                mapping.read(0, &mut text);
                let text = str::from_utf8(&text).ok();
                text.and_then(Summary::read).ok_or(Error::Unavailable)
            }
            other => Err(error(other)),
        });
        if content.is_some() {
            // Il servizio può non averla letta.
            for start in (0..mapping.length()).step_by(EMPTY.len()) {
                mapping.write(start, &EMPTY);
            }
        }
        result
    }
}

/// Errore indicato da una risposta che non è quella attesa.
fn error(reply: Reply<'_>) -> Error {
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

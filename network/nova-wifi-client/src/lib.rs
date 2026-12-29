//! Accesso dei programmi al servizio Wi-Fi.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::{CallError, MAX_HANDLES};
use nova_wifi_protocol::{MAX_LENGTH, PROTOCOL};

pub use nova_wifi_protocol::{Failure, Phase, Reply, Request, SERVICE, Security};

/// Un servizio bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(Failure),
    /// Il servizio non risponde o non c'è più.
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub phase: Phase,
    pub failure: Option<Failure>,
    pub signal: Option<i8>,
    pub searches: u32,
    pub is_searching: bool,
    /// Rete scelta; vuoto se non c'è.
    pub ssid: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    /// Vuoto se la rete è nascosta. Può non essere testo.
    pub ssid: Vec<u8>,
    pub signal: i8,
    pub security: Security,
}

/// Servizio Wi-Fi.
#[derive(Debug)]
pub struct Wifi(pub Channel);

impl Wifi {
    /// Cerca le reti vicine. È finita quando cambia `searches` di [`Self::state`].
    pub fn search(&self) -> Result<(), Error> {
        self.perform(&Request::Search)
    }

    /// Reti dell'ultima ricerca, dal segnale più forte.
    pub fn networks(&self) -> Result<Vec<Network>, Error> {
        let mut networks = Vec::new();
        for index in 0.. {
            let network = self.ask(&Request::GetNetwork(index), |reply| match reply {
                Reply::Network(network) => Ok(Some(Network {
                    ssid: network.ssid.into(),
                    signal: network.signal,
                    security: network.security,
                })),
                Reply::Refused(Failure::NotFound) => Ok(None),
                other => Err(error(other)),
            })?;
            match network {
                Some(network) => networks.push(network),
                None => break,
            }
        }
        Ok(networks)
    }

    /// Sceglie una rete. Senza password deve essere aperta. L'esito si legge con [`Self::state`].
    pub fn connect(&self, ssid: &[u8], passphrase: Option<&str>) -> Result<(), Error> {
        self.perform(&Request::Connect { ssid, passphrase })
    }

    /// Lascia la rete e ne dimentica la password.
    pub fn disconnect(&self) -> Result<(), Error> {
        self.perform(&Request::Disconnect)
    }

    pub fn state(&self) -> Result<State, Error> {
        self.ask(&Request::State, |reply| match reply {
            Reply::State(state) => Ok(State {
                phase: state.phase,
                failure: state.failure,
                signal: state.signal,
                searches: state.searches,
                is_searching: state.is_searching,
                ssid: state.ssid.into(),
            }),
            other => Err(error(other)),
        })
    }

    /// Prima metà di una richiesta di chi avvia il sistema, che intanto deve attendere anche altro.
    pub fn send(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), CallError> {
        let mut data = [0; MAX_LENGTH];
        let length = request.encode(&mut data).ok_or(CallError::Argument)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind: request.kind(),
            data: &data[..length],
            ..Message::default()
        };
        let result = self.0.send(&mut message, timeout);
        // Può contenere una password. `black_box` impedisce al compilatore di saltare la cancellazione.
        data.fill(0);
        core::hint::black_box(&data);
        result
    }

    /// Seconda metà di [`Self::send`], per una richiesta di sessione: il suo canale.
    pub fn receive(&self, timeout: Option<Duration>) -> Result<Result<Self, Error>, CallError> {
        self.receive_with(timeout, |reply, [channel, ..]| match (reply, channel) {
            (Reply::Shared, Some(channel)) => Ok(Self(Channel(channel))),
            (other, _) => Err(error(other)),
        })
    }

    /// Per il servizio di rete: indirizzo della scheda e handle della sua porta.
    pub fn open_card(&self) -> Result<([u8; 6], [Option<Handle>; MAX_HANDLES]), Error> {
        self.send(&Request::OpenCard, TIMEOUT)
            .and_then(|()| {
                self.receive_with(TIMEOUT, |reply, handles| match reply {
                    Reply::Card(address) => Ok((address, handles)),
                    other => Err(error(other)),
                })
            })
            .unwrap_or(Err(Error::Unavailable))
    }

    fn receive_with<T>(
        &self,
        timeout: Option<Duration>,
        read: impl FnOnce(Reply<'_>, [Option<Handle>; MAX_HANDLES]) -> Result<T, Error>,
    ) -> Result<Result<T, Error>, CallError> {
        let mut data = [0; MAX_LENGTH];
        let received = self.0.receive(&mut data, timeout)?;
        let reply = Reply::decode(received.kind, &data[..received.length]);
        let reply = reply.filter(|_| received.protocol == PROTOCOL);
        Ok(match reply {
            Some(reply) => read(reply, received.handles),
            None => Err(Error::Unavailable),
        })
    }

    fn ask<T>(
        &self,
        request: &Request<'_>,
        read: impl FnOnce(Reply<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.send(request, TIMEOUT)
            .and_then(|()| self.receive_with(TIMEOUT, |reply, _| read(reply)))
            .unwrap_or(Err(Error::Unavailable))
    }

    fn perform(&self, request: &Request<'_>) -> Result<(), Error> {
        self.ask(request, |reply| match reply {
            Reply::Done => Ok(()),
            other => Err(error(other)),
        })
    }
}

/// Errore indicato da una risposta che non è quella attesa.
fn error(reply: Reply<'_>) -> Error {
    match reply {
        Reply::Refused(failure) => Error::Refused(failure),
        _ => Error::Unavailable,
    }
}

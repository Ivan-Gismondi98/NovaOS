//! Accesso dei programmi al servizio Wi-Fi.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::{CallError, MAX_HANDLES};
use nova_wifi_protocol::{MAX_LENGTH, PROTOCOL};

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Unica richiesta di [`Door`].
const OPEN: u32 = 0x100;

pub use nova_wifi_protocol::{
    Failure, MAX_PASSPHRASE, MAX_SSID, Name, Phase, Reply, Request, SERVICE, Security,
};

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

/// Una rete conservata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub ssid: Vec<u8>,
    /// Indirizzo con cui il computer si presenta, se è già stato scelto e la scheda c'è.
    pub address: Option<[u8; 6]>,
    /// È quello dato dal costruttore alla scheda.
    pub is_card: bool,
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
        self.list(|index| {
            self.ask(&Request::GetNetwork(index), |reply| match reply {
                Reply::Network(network) => Ok(Some(Network {
                    ssid: network.ssid.into(),
                    signal: network.signal,
                    security: network.security,
                })),
                Reply::Refused(Failure::NotFound) => Ok(None),
                other => Err(error(other)),
            })
        })
    }

    /// Risposte dalla prima posizione fino a quella che manca.
    fn list<T>(&self, get: impl Fn(u32) -> Result<Option<T>, Error>) -> Result<Vec<T>, Error> {
        let mut items = Vec::new();
        for index in 0.. {
            match get(index)? {
                Some(item) => items.push(item),
                None => break,
            }
        }
        Ok(items)
    }

    /// Sceglie una rete. Senza password deve essere aperta. L'esito si legge con [`Self::state`].
    /// Una password accettata si conserva. Una rete nascosta va chiamata per nome, e chi ascolta lo scopre.
    pub fn connect(
        &self,
        ssid: &[u8],
        passphrase: Option<&str>,
        is_hidden: bool,
    ) -> Result<(), Error> {
        self.perform(&Request::Connect {
            ssid,
            passphrase,
            is_hidden,
        })
    }

    /// Come [`Self::connect`], con la password conservata.
    pub fn connect_saved(&self, ssid: &[u8]) -> Result<(), Error> {
        self.perform(&Request::ConnectSaved(ssid))
    }

    /// Reti conservate, dalla prima.
    pub fn saved(&self) -> Result<Vec<Saved>, Error> {
        self.list(|index| {
            self.ask(&Request::GetSaved(index), |reply| match reply {
                Reply::Saved(saved) => Ok(Some(Saved {
                    ssid: saved.ssid.into(),
                    address: saved.address,
                    is_card: saved.is_card,
                })),
                Reply::Refused(Failure::NotFound) => Ok(None),
                other => Err(error(other)),
            })
        })
    }

    /// Elimina una password conservata, e lascia la rete se è in uso.
    pub fn forget(&self, ssid: &[u8]) -> Result<(), Error> {
        self.perform(&Request::Forget(ssid))
    }

    /// Sceglie se presentarsi a una rete conservata con l'indirizzo della scheda o con uno solo per lei. Se è in uso
    /// il computer si ricollega.
    pub fn choose_address(&self, ssid: &[u8], is_card: bool) -> Result<(), Error> {
        self.perform(&Request::ChooseAddress { ssid, is_card })
    }

    /// Lascia la rete. Il servizio non si collega più da solo, finché non se ne sceglie un'altra.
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
    /// `secrets` accompagna [`Request::OpenSession`].
    pub fn send(
        &self,
        request: &Request<'_>,
        secrets: Option<Handle>,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        let mut data = [0; MAX_LENGTH];
        let length = request.encode(&mut data).ok_or(CallError::Argument)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind: request.kind(),
            data: &data[..length],
            handles: [secrets, None, None, None],
        };
        let result = self.0.send(&mut message, timeout);
        // Può contenere una password. `black_box` impedisce al compilatore di saltare la cancellazione.
        data.fill(0);
        core::hint::black_box(&data);
        result
    }

    /// Seconda metà di [`Self::send`], per una richiesta di sessione o di [`Request::Share`]: il canale.
    pub fn receive(&self, timeout: Option<Duration>) -> Result<Result<Self, Error>, CallError> {
        self.receive_with(timeout, |reply, [channel, ..]| match (reply, channel) {
            (Reply::Shared, Some(channel)) => Ok(Self(Channel(channel))),
            (other, _) => Err(error(other)),
        })
    }

    /// Per il servizio di rete: indirizzo della scheda e handle della sua porta.
    pub fn open_card(&self) -> Result<([u8; 6], [Option<Handle>; MAX_HANDLES]), Error> {
        self.send(&Request::OpenCard, None, TIMEOUT)
            .and_then(|()| {
                self.receive_with(TIMEOUT, |reply, handles| match reply {
                    Reply::Card(address) => Ok((address, handles)),
                    other => Err(error(other)),
                })
            })
            .unwrap_or(Err(Error::Unavailable))
    }

    /// Per il servizio di rete: indirizzo della scheda, da chiedere a ogni nuovo collegamento.
    pub fn address(&self) -> Result<[u8; 6], Error> {
        self.send(&Request::GetAddress, None, TIMEOUT)
            .and_then(|()| {
                self.receive_with(TIMEOUT, |reply, _| match reply {
                    Reply::Card(address) => Ok(address),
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
        self.send(request, None, TIMEOUT)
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

/// Ingresso con cui una sessione raggiunge il servizio. Dopo un'interruzione se ne può chiedere un altro canale.
#[derive(Debug)]
pub struct Door(pub Channel);

impl Door {
    pub fn open(&self) -> Result<Wifi, Error> {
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
            .map(|channel| Wifi(Channel(channel)))
            .ok_or(Error::Unavailable)
    }
}

/// Risponde a una richiesta di [`Door::open`] già arrivata, con ciò che restituisce `open`. Falso se l'ingresso non
/// serve più: il programma lo ha chiuso o non segue il protocollo.
pub fn answer_door(door: &Channel, open: impl FnOnce() -> Option<Wifi>) -> bool {
    match door.receive(&mut [], NOW) {
        Err(CallError::TimedOut) => return true,
        Ok(received) if (received.protocol, received.kind) == (PROTOCOL, OPEN) => {}
        _ => return false,
    }
    let mut message = Message {
        protocol: PROTOCOL,
        kind: OPEN,
        data: &[],
        handles: [open().map(|wifi| wifi.0.0), None, None, None],
    };
    door.send(&mut message, NOW).is_ok()
}

/// Il servizio raggiunto da un ingresso, che si riapre dopo una sua interruzione.
#[derive(Debug)]
pub struct Link {
    door: Door,
    wifi: Option<Wifi>,
}

impl Link {
    #[must_use]
    pub fn new(door: Door) -> Self {
        Self { door, wifi: None }
    }

    /// Una richiesta, ripetuta su un canale nuovo se il servizio è ripartito.
    pub fn perform<T>(
        &mut self,
        operation: impl Fn(&Wifi) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if let Some(wifi) = &self.wifi {
            match operation(wifi) {
                Err(Error::Unavailable) => self.wifi = None,
                result => return result,
            }
        }
        let wifi = self.door.open()?;
        let result = operation(&wifi);
        if !matches!(result, Err(Error::Unavailable)) {
            self.wifi = Some(wifi);
        }
        result
    }
}

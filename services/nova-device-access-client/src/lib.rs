//! Accesso della sessione alle autorizzazioni delle schede collegate a computer acceso.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_device_access_protocol::{MAX_LENGTH, PROTOCOL, TICKET};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle, Message};

pub use nova_device_access_protocol::{
    Card, Failure, Function, Kind, Known, MAX_CLIENTS, MAX_FUNCTIONS, Reply, Request, SERVICE,
    State, kinds,
};

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Il programma iniziale risponde tra un controllo e l'altro, che può comprendere il riavvio di un servizio.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(Failure),
    /// Nessuno risponde.
    Unavailable,
}

/// Schede che si possono collegare e togliere a computer acceso.
#[derive(Debug)]
pub struct Cards(pub Channel);

impl Cards {
    /// Evento segnalato quando una scheda arriva, viene tolta o cambia stato. Quello chiesto in precedenza non vale più.
    pub fn watch(&self) -> Result<Event, Error> {
        match self.ask(&Request::Watch)? {
            (Reply::Watching, Some(event)) => Ok(Event(event)),
            _ => Err(Error::Unavailable),
        }
    }

    /// Un altro canale con le stesse possibilità e un proprio [`Self::watch`]. Sono [`MAX_CLIENTS`] in tutto: chiudere un
    /// canale libera il suo posto.
    pub fn share(&self) -> Result<Self, Error> {
        match self.ask(&Request::Share)? {
            (Reply::Shared, Some(channel)) => Ok(Self(Channel(channel))),
            _ => Err(Error::Unavailable),
        }
    }

    /// Scheda alla posizione indicata, o `None` se sono finite.
    pub fn card(&self, index: u32) -> Result<Option<Card>, Error> {
        match self.ask(&Request::GetCard(index)) {
            Ok((Reply::Card(card), _)) => Ok(Some(card)),
            Err(Error::Refused(Failure::NotFound)) => Ok(None),
            Err(error) => Err(error),
            Ok(_) => Err(Error::Unavailable),
        }
    }

    /// Attiva una scheda finché viene tolta o il computer si spegne oppure, con `is_permanent`, anche le volte successive.
    /// `ticket` viene dal servizio di identità, con `AuthorizeDevice`.
    pub fn allow(&self, ticket: [u8; TICKET], card: u32, is_permanent: bool) -> Result<(), Error> {
        self.perform(&Request::Allow {
            ticket,
            card,
            is_permanent,
        })
    }

    /// Toglie l'autorizzazione a una scheda in uso. L'esito si legge nel suo stato.
    pub fn revoke(&self, ticket: [u8; TICKET], card: u32) -> Result<(), Error> {
        self.perform(&Request::Revoke { ticket, card })
    }

    /// Ferma subito una scheda che non finisce di chiudersi, dopo che l'utente ha accettato di perdere le modifiche non
    /// ancora scritte.
    pub fn stop(&self, card: u32) -> Result<(), Error> {
        self.perform(&Request::Stop(card))
    }

    /// Scheda con un'autorizzazione permanente alla posizione indicata, o `None` se sono finite.
    pub fn known(&self, index: u32) -> Result<Option<Known>, Error> {
        match self.ask(&Request::GetKnown(index)) {
            Ok((Reply::Known(known), _)) => Ok(Some(known)),
            Err(Error::Refused(Failure::NotFound)) => Ok(None),
            Err(error) => Err(error),
            Ok(_) => Err(Error::Unavailable),
        }
    }

    /// Toglie l'autorizzazione permanente a una scheda che non è collegata.
    pub fn forget(&self, ticket: [u8; TICKET], serial: u64) -> Result<(), Error> {
        self.perform(&Request::Forget { ticket, serial })
    }

    /// Lascia ferma una scheda.
    pub fn refuse(&self, card: u32) -> Result<(), Error> {
        self.perform(&Request::Refuse(card))
    }

    fn perform(&self, request: &Request) -> Result<(), Error> {
        match self.ask(request)? {
            (Reply::Done, _) => Ok(()),
            _ => Err(Error::Unavailable),
        }
    }

    fn ask(&self, request: &Request) -> Result<(Reply, Option<Handle>), Error> {
        let mut data = [0; MAX_LENGTH];
        let length = request.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind: request.kind(),
            data: &data[..length],
            ..Message::default()
        };
        let mut answer = [0; MAX_LENGTH];
        let received = self
            .0
            .send(&mut message, TIMEOUT)
            .and_then(|()| self.0.receive(&mut answer, TIMEOUT));
        let received = received.map_err(|_| Error::Unavailable)?;
        let [handle, ..] = received.handles;
        let reply = Reply::decode(received.kind, &answer[..received.length]);
        match reply.filter(|_| received.protocol == PROTOCOL) {
            Some(Reply::Refused(failure)) => Err(Error::Refused(failure)),
            Some(reply) => Ok((reply, handle)),
            None => Err(Error::Unavailable),
        }
    }
}

/// Risponde a una richiesta già arrivata, con ciò che restituisce `answer`. Falso se il canale non serve più: la sessione
/// lo ha chiuso o non legge le risposte.
pub fn answer(channel: &Channel, answer: impl FnOnce(Request) -> (Reply, Option<Handle>)) -> bool {
    let mut data = [0; MAX_LENGTH];
    let received = match channel.receive(&mut data, NOW) {
        Ok(received) => received,
        Err(CallError::TimedOut) => return true,
        Err(_) => return false,
    };
    let request = Request::decode(received.kind, &data[..received.length]);
    let (reply, handle) = match request.filter(|_| received.protocol == PROTOCOL) {
        Some(request) => answer(request),
        None => (Reply::Refused(Failure::Request), None),
    };
    let (kind, length) = reply.encode(&mut data);
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data: &data[..length],
        handles: [handle, None, None, None],
    };
    channel.send(&mut message, NOW).is_ok()
}

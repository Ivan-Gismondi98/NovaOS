//! Accesso al servizio delle preferenze.
//!
//! La sessione riceve un ingresso, [`Door`], da cui ottiene il proprio canale, [`Settings`]. Se il servizio si
//! interrompe il canale si chiude e dall'ingresso se ne ottiene un altro. A chi ha aperto l'ingresso spetta
//! [`answer_door`].

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_preferences::protocol::PROTOCOL;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};

pub use nova_permissions::Owner;
pub use nova_preferences::protocol::{Refusal, Reply, Request, SERVICE};
pub use nova_preferences::{
    Applications, Energy, Folders, Gestures, MAX_TEXT, Notifications, Preferences,
};

/// Chi risponde a un ingresso può dover attendere il servizio.
const DOOR_TIMEOUT: Option<Duration> = Some(Duration::from_secs(90));
const NOW: Option<Duration> = Some(Duration::ZERO);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(Refusal),
    /// Il servizio non è raggiungibile o non risponde in tempo.
    Call(CallError),
    /// La risposta non corrisponde alla richiesta, oppure la richiesta è troppo lunga.
    Protocol,
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

/// Spazio per i dati di una risposta.
pub type Buffer = [u8; MAX_TEXT];

/// Canale verso il servizio, con i diritti di un solo ruolo.
#[derive(Debug)]
pub struct Settings(pub Channel);

impl Settings {
    /// Invia una richiesta e attende la risposta, con l'eventuale canale o avviso.
    pub fn ask<'b>(
        &self,
        request: &Request<'_>,
        buffer: &'b mut Buffer,
        timeout: Option<Duration>,
    ) -> Result<(Reply<'b>, Option<Handle>), Error> {
        self.send(request, timeout)?;
        self.receive(buffer, timeout)
    }

    /// Come [`Self::ask`], quando la risposta attesa è [`Reply::Done`].
    pub fn perform(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        match self.ask(request, &mut [0; MAX_TEXT], timeout)? {
            (Reply::Done, _) => Ok(()),
            _ => Err(Error::Protocol),
        }
    }

    /// Preferenze dell'utente a cui appartiene il canale.
    pub fn read(&self, timeout: Option<Duration>) -> Result<Preferences, Error> {
        match self.ask(&Request::Read, &mut [0; MAX_TEXT], timeout)? {
            (Reply::Text(text), _) => Preferences::parse(text).map_err(|_| Error::Protocol),
            _ => Err(Error::Protocol),
        }
    }

    /// Applicazioni preferite e recenti dello stesso utente.
    pub fn read_applications(&self, timeout: Option<Duration>) -> Result<Applications, Error> {
        match self.ask(&Request::ReadApplications, &mut [0; MAX_TEXT], timeout)? {
            (Reply::Text(text), _) => Applications::parse(text).map_err(|_| Error::Protocol),
            _ => Err(Error::Protocol),
        }
    }

    /// Come lo stesso utente vuole ricevere le notifiche.
    pub fn read_folders(&self, timeout: Option<Duration>) -> Result<Folders, Error> {
        match self.ask(&Request::ReadFolders, &mut [0; MAX_TEXT], timeout)? {
            (Reply::Text(text), _) => Folders::parse(text).map_err(|_| Error::Protocol),
            _ => Err(Error::Protocol),
        }
    }

    pub fn read_notifications(&self, timeout: Option<Duration>) -> Result<Notifications, Error> {
        match self.ask(&Request::ReadNotifications, &mut [0; MAX_TEXT], timeout)? {
            (Reply::Text(text), _) => Notifications::parse(text).map_err(|_| Error::Protocol),
            _ => Err(Error::Protocol),
        }
    }

    /// Come lo stesso utente vuole usare mouse, tasti e gesti.
    pub fn read_gestures(&self, timeout: Option<Duration>) -> Result<Gestures, Error> {
        match self.ask(&Request::ReadGestures, &mut [0; MAX_TEXT], timeout)? {
            (Reply::Text(text), _) => Gestures::parse(text).map_err(|_| Error::Protocol),
            _ => Err(Error::Protocol),
        }
    }

    pub fn send(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        send(&self.0, request, timeout)
    }

    pub fn receive<'b>(
        &self,
        buffer: &'b mut Buffer,
        timeout: Option<Duration>,
    ) -> Result<(Reply<'b>, Option<Handle>), Error> {
        receive(&self.0, buffer, timeout)
    }
}

fn receive<'b>(
    channel: &Channel,
    buffer: &'b mut Buffer,
    timeout: Option<Duration>,
) -> Result<(Reply<'b>, Option<Handle>), Error> {
    let received = channel.receive(buffer, timeout)?;
    let [handle, ..] = received.handles;
    let reply = Reply::decode(received.kind, &buffer[..received.length]);
    match reply.filter(|_| received.protocol == PROTOCOL) {
        Some(Reply::Refused(refusal)) => Err(Error::Refused(refusal)),
        Some(reply) => Ok((reply, handle)),
        None => Err(Error::Protocol),
    }
}

fn send(channel: &Channel, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
    let mut buffer = [0; MAX_TEXT];
    let (kind, data) = request.encode(&mut buffer).ok_or(Error::Protocol)?;
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data,
        ..Message::default()
    };
    Ok(channel.send(&mut message, timeout)?)
}

/// Ingresso al servizio, valido anche dopo una sua interruzione.
#[derive(Debug)]
pub struct Door(pub Channel);

impl Door {
    /// Ottiene un nuovo canale. Il servizio può dover ripartire, quindi l'attesa può durare qualche secondo.
    pub fn open(&self) -> Result<Settings, Error> {
        send(&self.0, &Request::Renew, DOOR_TIMEOUT)?;
        let mut data = [0; MAX_TEXT];
        match receive(&self.0, &mut data, DOOR_TIMEOUT)? {
            (Reply::Shared, Some(handle)) => Ok(Settings(Channel(handle))),
            _ => Err(Error::Protocol),
        }
    }
}

/// Risponde a una richiesta di [`Door::open`] già arrivata, con ciò che restituisce `open`. Falso se l'ingresso
/// non serve più: il programma lo ha chiuso o non segue il protocollo.
pub fn answer_door(door: &Channel, open: impl FnOnce() -> Option<Settings>) -> bool {
    let mut data = [0; MAX_TEXT];
    let request = match door.receive(&mut data, NOW) {
        Err(CallError::TimedOut) => return true,
        Ok(received) if received.protocol == PROTOCOL => {
            Request::decode(received.kind, &data[..received.length])
        }
        _ => None,
    };
    if request != Some(Request::Renew) {
        return false;
    }
    let settings = open();
    let reply = match settings {
        Some(_) => Reply::Shared,
        None => Reply::Refused(Refusal::Unavailable),
    };
    let mut buffer = [0; MAX_TEXT];
    let Some((kind, data)) = reply.encode(&mut buffer) else {
        return false;
    };
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data,
        handles: [settings.map(|settings| settings.0.0), None, None, None],
    };
    door.send(&mut message, NOW).is_ok()
}

//! Accesso dei programmi ai suoni di sistema.
//!
//! Un programma segnala un evento; il servizio decide se si sente, secondo le scelte dell'utente. Il canale
//! di una sessione permette anche di cambiarle.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::SharedMemory;
use nova_rt::{CallError, Rights};

use nova_system_sounds::protocol::PROTOCOL;
pub use nova_system_sounds::protocol::{MAX_LENGTH, Outcome, Refusal, Reply, Request, SERVICE};
pub use nova_system_sounds::{MAX_FILE, Preset, Profile, Volume};

const PAGE: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Il servizio ha rifiutato la richiesta.
    Refused(Refusal),
    /// Il kernel ha rifiutato l'invio o la ricezione, anche perché è scaduto il tempo.
    Call(CallError),
    /// Il servizio non rispetta il protocollo.
    Protocol,
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

/// Eventi quasi contemporanei, come una finestra che si chiude e l'avviso che ne segue.
const MAX_UNANSWERED: usize = 4;

/// Segnala eventi senza mai attendere: per i programmi con finestre, che non possono fermarsi per un suono.
#[derive(Debug)]
pub struct Notifier {
    sounds: SystemSounds,
    /// Eventi a cui il servizio non ha ancora risposto.
    unanswered: usize,
}

impl Notifier {
    #[must_use]
    pub fn new(sounds: SystemSounds) -> Self {
        Self {
            sounds,
            unanswered: 0,
        }
    }

    /// Un evento si perde se il servizio non funziona o è in ritardo.
    pub fn play(&mut self, id: &str) {
        const NOW: Option<Duration> = Some(Duration::ZERO);
        while self.unanswered > 0 {
            if let Err(Error::Call(_)) = self.sounds.receive(&mut [0; MAX_LENGTH], NOW) {
                break;
            }
            self.unanswered -= 1;
        }
        if self.unanswered < MAX_UNANSWERED && self.sounds.send(&Request::Play(id), NOW).is_ok() {
            self.unanswered += 1;
        }
    }
}

/// Servizio dei suoni di sistema.
#[derive(Debug)]
pub struct SystemSounds(pub Channel);

impl SystemSounds {
    /// Segnala un evento e attende che il suono inizi, non che finisca.
    pub fn play(&self, id: &str, timeout: Option<Duration>) -> Result<Outcome, Error> {
        self.start(&Request::Play(id), timeout)
    }

    /// Fa sentire un suono, anche se è spento.
    pub fn preview(&self, id: &str, timeout: Option<Duration>) -> Result<Outcome, Error> {
        self.start(&Request::Preview(id), timeout)
    }

    fn start(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<Outcome, Error> {
        match self.ask(request, &mut [0; MAX_LENGTH], timeout)? {
            (Reply::Outcome(outcome), _) => Ok(outcome),
            _ => Err(Error::Protocol),
        }
    }

    /// Esegue una richiesta che non restituisce nulla.
    pub fn perform(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        match self.ask(request, &mut [0; MAX_LENGTH], timeout)? {
            (Reply::Done, _) => Ok(()),
            _ => Err(Error::Protocol),
        }
    }

    /// Usa il contenuto di un file WAV al posto del suono di un evento.
    pub fn replace(&self, id: &str, file: &[u8], timeout: Option<Duration>) -> Result<(), Error> {
        if file.is_empty() || file.len() > MAX_FILE {
            return Err(Error::Refused(Refusal::Wave));
        }
        let memory = SharedMemory::new(file.len().next_multiple_of(PAGE))?;
        memory.map(true)?.write(0, file);
        let handle = memory.0.duplicate(Rights::READ | Rights::TRANSFER)?;
        let length = file.len() as u32;
        self.send_with(&Request::Replace { id, length }, Some(handle), timeout)?;
        match self.receive(&mut [0; MAX_LENGTH], timeout)? {
            (Reply::Done, _) => Ok(()),
            _ => Err(Error::Protocol),
        }
    }

    /// Chiede un canale da consegnare a un'applicazione, che potrà chiedere solo i suoni generici.
    pub fn share_application(&self, timeout: Option<Duration>) -> Result<Self, Error> {
        self.share(&Request::ShareApplication, timeout)
    }

    /// Chiede un canale da consegnare a un componente del sistema, che potrà solo segnalare eventi.
    pub fn share_service(&self, timeout: Option<Duration>) -> Result<Self, Error> {
        self.share(&Request::ShareService, timeout)
    }

    /// Chiede un canale da consegnare alle impostazioni, che potranno cambiare le preferenze di questa sessione.
    pub fn share_settings(&self, timeout: Option<Duration>) -> Result<Self, Error> {
        self.share(&Request::ShareSettings, timeout)
    }

    /// Chiede un canale da consegnare al programma che gestisce i file, che potrà segnalare solo gli eventi del Cestino.
    pub fn share_files(&self, timeout: Option<Duration>) -> Result<Self, Error> {
        self.share(&Request::ShareFiles, timeout)
    }

    fn share(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<Self, Error> {
        match self.ask(request, &mut [0; MAX_LENGTH], timeout)? {
            (Reply::Shared, Some(channel)) => Ok(channel),
            _ => Err(Error::Protocol),
        }
    }

    /// Invia una richiesta e attende la risposta, con il canale che eventualmente contiene.
    pub fn ask<'a>(
        &self,
        request: &Request<'_>,
        buffer: &'a mut [u8; MAX_LENGTH],
        timeout: Option<Duration>,
    ) -> Result<(Reply<'a>, Option<Self>), Error> {
        self.send(request, timeout)?;
        self.receive(buffer, timeout)
    }

    /// Prima metà di [`Self::ask`], per chi intanto deve attendere anche altro.
    pub fn send(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        self.send_with(request, None, timeout)
    }

    fn send_with(
        &self,
        request: &Request<'_>,
        handle: Option<Handle>,
        timeout: Option<Duration>,
    ) -> Result<(), Error> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            handles: [handle, None, None, None],
        };
        Ok(self.0.send(&mut message, timeout)?)
    }

    /// Seconda metà di [`Self::ask`].
    pub fn receive<'a>(
        &self,
        buffer: &'a mut [u8; MAX_LENGTH],
        timeout: Option<Duration>,
    ) -> Result<(Reply<'a>, Option<Self>), Error> {
        let received = self.0.receive(buffer, timeout)?;
        let [channel, ..] = received.handles;
        let reply = Reply::decode(received.kind, &buffer[..received.length]);
        match reply.filter(|_| received.protocol == PROTOCOL) {
            Some(Reply::Refused(refusal)) => Err(Error::Refused(refusal)),
            Some(reply) => Ok((reply, channel.map(|channel| Self(Channel(channel))))),
            None => Err(Error::Protocol),
        }
    }
}

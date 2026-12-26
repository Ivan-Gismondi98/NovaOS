//! Accesso al gestore delle applicazioni.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::collections::VecDeque;
use alloc::string::String;
use core::time::Duration;

use nova_app_protocol::{MAX_LENGTH, PROTOCOL};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};

pub use nova_app_protocol::{Ended, Outcome, Refusal, Reply, Request, SERVICE};

const NOW: Option<Duration> = Some(Duration::ZERO);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(Refusal),
    /// Il gestore non è raggiungibile o non risponde in tempo.
    Call(CallError),
    /// La risposta non corrisponde alla richiesta, oppure il nome è troppo lungo.
    Protocol,
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

/// Collegamento della scrivania con il gestore.
#[derive(Debug)]
pub struct Applications {
    channel: Channel,
    /// Arrivati mentre si attendeva una risposta.
    ended: VecDeque<Ended>,
}

impl Applications {
    #[must_use]
    pub fn new(channel: Channel) -> Self {
        Self {
            channel,
            ended: VecDeque::new(),
        }
    }

    /// Avvia un'applicazione e ne restituisce il numero.
    pub fn launch(&mut self, name: &str, timeout: Option<Duration>) -> Result<u32, Error> {
        match self.ask(&Request::Launch(name), timeout)? {
            Reply::Started(id) => Ok(id),
            _ => Err(Error::Protocol),
        }
    }

    /// Applicazione avviata alla posizione indicata, con il suo numero.
    pub fn running(
        &mut self,
        index: u32,
        timeout: Option<Duration>,
    ) -> Result<Option<(u32, String)>, Error> {
        match self.ask(&Request::GetRunning(index), timeout) {
            Ok(Reply::Running { id, name }) => Ok(Some((id, name))),
            Err(Error::Refused(Refusal::NotFound)) => Ok(None),
            Err(error) => Err(error),
            Ok(_) => Err(Error::Protocol),
        }
    }

    /// Invia una richiesta la cui risposta attesa è [`Reply::Done`].
    pub fn perform(
        &mut self,
        request: &Request<'_>,
        timeout: Option<Duration>,
    ) -> Result<(), Error> {
        match self.ask(request, timeout)? {
            Reply::Done => Ok(()),
            _ => Err(Error::Protocol),
        }
    }

    /// Dopo un errore di tipo [`Error::Call`] il collegamento non si può più usare: la risposta potrebbe
    /// arrivare in seguito.
    pub fn ask(
        &mut self,
        request: &Request<'_>,
        timeout: Option<Duration>,
    ) -> Result<Reply, Error> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data).ok_or(Error::Protocol)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        self.channel.send(&mut message, timeout)?;
        loop {
            match self.receive(timeout)? {
                Received::Ended(ended) => self.ended.push_back(ended),
                Received::Reply(Reply::Refused(refusal)) => return Err(Error::Refused(refusal)),
                Received::Reply(reply) => return Ok(reply),
            }
        }
    }

    /// Prossima applicazione finita, se ce n'è una. Quando [`Self::handle`] è pronto conviene chiamarla
    /// finché restituisce `None`.
    pub fn ended(&mut self) -> Result<Option<Ended>, Error> {
        if let Some(ended) = self.ended.pop_front() {
            return Ok(Some(ended));
        }
        match self.receive(NOW) {
            Ok(Received::Ended(ended)) => Ok(Some(ended)),
            Ok(Received::Reply(_)) => Err(Error::Protocol),
            Err(Error::Call(CallError::TimedOut)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Da attendere, insieme ad altro, per sapere quando un'applicazione finisce.
    #[must_use]
    pub fn handle(&self) -> &Handle {
        &self.channel.0
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Received, Error> {
        let mut data = [0; MAX_LENGTH];
        let received = self.channel.receive(&mut data, timeout)?;
        if received.protocol != PROTOCOL {
            return Err(Error::Protocol);
        }
        let data = &data[..received.length];
        if let Some(ended) = Ended::decode(received.kind, data) {
            return Ok(Received::Ended(ended));
        }
        let reply = Reply::decode(received.kind, data);
        reply.map(Received::Reply).ok_or(Error::Protocol)
    }
}

enum Received {
    Reply(Reply),
    Ended(Ended),
}

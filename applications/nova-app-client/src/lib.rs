//! Accesso al gestore delle applicazioni.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::collections::VecDeque;
use alloc::string::String;
use core::time::Duration;

use nova_app_protocol::{MAX_LENGTH, OPEN, PROTOCOL, SHOW_PAGE};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};

pub use nova_app_protocol::{
    DESKTOP, Ended, FONTS, FilesPage, MemoryAlert, MemoryLevel, Opening, Order, Outcome, Refusal,
    Reply, Request, SERVICE, Volume,
};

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

/// Ciò che arriva dal gestore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Incoming {
    /// Alla richiesta più vecchia ancora senza risposta.
    Reply(Reply),
    Ended(Ended),
    /// Solo alla scrivania.
    MemoryAlert(MemoryAlert),
    /// Solo alle impostazioni e a RustyFiles: la pagina che l'utente vuole vedere.
    Page(String),
    /// Solo alla scrivania: ciò che l'utente ha chiesto di aprire altrove, un [`Opening`].
    Open(String),
}

/// Collegamento della scrivania, o di un'applicazione del sistema, con il gestore.
#[derive(Debug)]
pub struct Applications {
    channel: Channel,
    /// Arrivati mentre si attendeva una risposta.
    ended: VecDeque<Ended>,
    /// Conta solo l'ultima.
    page: Option<String>,
    alert: Option<MemoryAlert>,
    wanted: VecDeque<String>,
}

impl Applications {
    #[must_use]
    pub fn new(channel: Channel) -> Self {
        Self {
            channel,
            ended: VecDeque::new(),
            page: None,
            alert: None,
            wanted: VecDeque::new(),
        }
    }

    /// Avvia un'applicazione e ne restituisce il numero.
    pub fn launch(&mut self, name: &str, timeout: Option<Duration>) -> Result<u32, Error> {
        match self.ask(&Request::Launch(name), timeout)? {
            Reply::Started(id) => Ok(id),
            _ => Err(Error::Protocol),
        }
    }

    /// Apre un'immagine dei documenti. `path` parte da quella cartella.
    pub fn show_picture(&mut self, path: &str, timeout: Option<Duration>) -> Result<u32, Error> {
        match self.ask(&Request::ShowPicture(path), timeout)? {
            Reply::Started(id) => Ok(id),
            _ => Err(Error::Protocol),
        }
    }

    /// Apre le impostazioni sulla pagina con questo nome.
    pub fn open_settings(&mut self, page: &str, timeout: Option<Duration>) -> Result<u32, Error> {
        match self.ask(&Request::OpenSettings(page), timeout)? {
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
        self.send(request, timeout)?;
        loop {
            match self.receive(timeout)? {
                Incoming::Ended(ended) => self.ended.push_back(ended),
                Incoming::Page(page) => self.page = Some(page),
                Incoming::MemoryAlert(alert) => self.alert = Some(alert),
                Incoming::Open(name) => self.wanted.push_back(name),
                Incoming::Reply(Reply::Refused(refusal)) => return Err(Error::Refused(refusal)),
                Incoming::Reply(reply) => return Ok(reply),
            }
        }
    }

    /// Invia una richiesta senza attendere la risposta, che arriva con [`Self::incoming`]. Nel frattempo non si può usare
    /// [`Self::ask`].
    pub fn send(&self, request: &Request<'_>, timeout: Option<Duration>) -> Result<(), Error> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data).ok_or(Error::Protocol)?;
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        Ok(self.channel.send(&mut message, timeout)?)
    }

    /// Prossima risposta o applicazione finita, se ce n'è una. Quando [`Self::handle`] è pronto conviene chiamarla
    /// finché restituisce `None`.
    pub fn incoming(&mut self) -> Result<Option<Incoming>, Error> {
        if let Some(ended) = self.ended.pop_front() {
            return Ok(Some(Incoming::Ended(ended)));
        }
        if let Some(alert) = self.alert.take() {
            return Ok(Some(Incoming::MemoryAlert(alert)));
        }
        if let Some(name) = self.wanted.pop_front() {
            return Ok(Some(Incoming::Open(name)));
        }
        match self.receive(NOW) {
            Ok(incoming) => Ok(Some(incoming)),
            Err(Error::Call(CallError::TimedOut)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Come [`Self::incoming`], per chi non ha richieste in attesa.
    pub fn ended(&mut self) -> Result<Option<Ended>, Error> {
        match self.incoming()? {
            Some(Incoming::Ended(ended)) => Ok(Some(ended)),
            Some(_) => Err(Error::Protocol),
            None => Ok(None),
        }
    }

    /// Per le impostazioni e RustyFiles, quando non hanno richieste in attesa: la pagina che l'utente ha chiesto altrove.
    pub fn page(&mut self) -> Result<Option<String>, Error> {
        loop {
            match self.receive(NOW) {
                Ok(Incoming::Page(page)) => self.page = Some(page),
                Ok(_) => return Err(Error::Protocol),
                Err(Error::Call(CallError::TimedOut)) => return Ok(self.page.take()),
                Err(error) => return Err(error),
            }
        }
    }

    /// Da attendere, insieme ad altro, per sapere quando arriva qualcosa.
    #[must_use]
    pub fn handle(&self) -> &Handle {
        &self.channel.0
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Incoming, Error> {
        let mut data = [0; MAX_LENGTH];
        let received = self.channel.receive(&mut data, timeout)?;
        if received.protocol != PROTOCOL {
            return Err(Error::Protocol);
        }
        let data = &data[..received.length];
        if let Some(ended) = Ended::decode(received.kind, data) {
            return Ok(Incoming::Ended(ended));
        }
        if let Some(alert) = MemoryAlert::decode(received.kind, data) {
            return Ok(Incoming::MemoryAlert(alert));
        }
        if received.kind == SHOW_PAGE {
            let page = str::from_utf8(data).map_err(|_| Error::Protocol)?;
            return Ok(Incoming::Page(page.into()));
        }
        if received.kind == OPEN {
            let name = str::from_utf8(data).map_err(|_| Error::Protocol)?;
            return Ok(Incoming::Open(name.into()));
        }
        let reply = Reply::decode(received.kind, data);
        reply.map(Incoming::Reply).ok_or(Error::Protocol)
    }
}

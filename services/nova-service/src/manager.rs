//! Rapporto con il gestore dei servizi.

use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_supervision::{
    CLIENT, CONNECT, CONNECTED, GROUP, MAX_NAME, PING, PONG, PROTOCOL, READY, RENEW, RESOURCES,
    UNAVAILABLE,
};

use crate::{MAX_CLIENTS, NOW, Resources};

/// Tempo massimo per la risposta a una richiesta di collegamento.
const CONNECT_TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Client annunciato dal gestore.
pub struct NewClient {
    pub channel: Channel,
    name: [u8; MAX_NAME],
    length: usize,
}

impl NewClient {
    /// Nome garantito dal gestore: è quello di un servizio, oppure è vuoto per chi ha avviato il gestore.
    #[must_use]
    pub fn name(&self) -> &str {
        str::from_utf8(&self.name[..self.length]).unwrap_or_default()
    }
}

/// Gestore che ha avviato il servizio.
pub struct Manager {
    channel: Channel,
    /// Arrivati mentre il servizio attendeva altro.
    clients: [Option<NewClient>; MAX_CLIENTS],
    resources: Option<Resources>,
}

impl Manager {
    /// `channel` è il canale ricevuto all'avvio.
    #[must_use]
    pub fn new(channel: Channel) -> Self {
        Self {
            channel,
            clients: [const { None }; MAX_CLIENTS],
            resources: None,
        }
    }

    /// Riceve le risorse della dichiarazione, che arrivano prima di ogni altra cosa. `None` se il gestore non
    /// ha seguito il protocollo.
    pub fn first_resources(&self) -> Result<Option<Resources>, CallError> {
        let received = self.channel.receive(&mut [], None)?;
        let is_expected = (received.protocol, received.kind) == (PROTOCOL, RESOURCES);
        Ok(is_expected.then_some(received.handles))
    }

    /// Da attendere insieme al resto; poi va chiamato [`Self::answer`].
    #[must_use]
    pub fn channel(&self) -> &Channel {
        &self.channel
    }

    /// Comunica che il servizio è pronto.
    pub fn announce(&self) -> Result<(), CallError> {
        self.channel.send(&mut message(READY, &[]), None)
    }

    /// Vero se attendendo altro sono arrivati client o risorse, di cui [`Self::channel`] non avvisa più.
    #[must_use]
    pub fn has_news(&self) -> bool {
        self.resources.is_some() || self.clients.iter().any(Option::is_some)
    }

    /// Client arrivato di recente.
    pub fn take_client(&mut self) -> Option<NewClient> {
        self.clients.iter_mut().find_map(Option::take)
    }

    /// Chiede di nuovo le risorse. Se la coda è piena la richiesta va persa.
    pub fn ask_resources(&self) {
        let _ = self.channel.send(&mut message(RENEW, &[]), NOW);
    }

    /// Risorse arrivate dopo [`Self::ask_resources`]: quelle disponibili ora, anche nessuna.
    pub fn take_resources(&mut self) -> Option<Resources> {
        self.resources.take()
    }

    /// Legge al massimo un messaggio. Falso se il canale è chiuso.
    pub fn answer(&mut self) -> Result<bool, CallError> {
        match self.receive(NOW) {
            Ok(_) | Err(CallError::TimedOut) => Ok(true),
            Err(CallError::Closed) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Chiede un canale verso un servizio dichiarato tra le dipendenze. `None` se non è disponibile.
    ///
    /// Intanto risponde ai controlli e conserva i client nuovi.
    pub fn connect(&mut self, name: &str) -> Result<Option<Channel>, CallError> {
        let mut request = message(CONNECT, name.as_bytes());
        self.channel.send(&mut request, CONNECT_TIMEOUT)?;
        loop {
            match self.receive(CONNECT_TIMEOUT)? {
                Some((CONNECTED, channel)) => return Ok(channel),
                Some((UNAVAILABLE, _)) => return Ok(None),
                _ => {}
            }
        }
    }

    /// Riceve un messaggio e restituisce tipo e canale di quelli che non sa trattare da solo.
    fn receive(
        &mut self,
        timeout: Option<Duration>,
    ) -> Result<Option<(u32, Option<Channel>)>, CallError> {
        let mut name = [0; MAX_NAME];
        let received = self.channel.receive(&mut name, timeout)?;
        if (received.protocol, received.kind) == (PROTOCOL, RESOURCES) {
            self.resources = Some(received.handles);
            return Ok(None);
        }
        let [handle, ..] = received.handles;
        match (received.protocol, received.kind, handle.map(Channel)) {
            (PROTOCOL, PING, _) => self.channel.send(&mut message(PONG, &[]), NOW)?,
            (PROTOCOL, CLIENT, Some(channel)) => {
                // Senza posto il canale si chiude e il client lo viene a sapere.
                if let Some(slot) = self.clients.iter_mut().find(|slot| slot.is_none()) {
                    *slot = Some(NewClient {
                        channel,
                        name,
                        length: received.length,
                    });
                }
            }
            (PROTOCOL, kind, channel) => return Ok(Some((kind, channel))),
            _ => {}
        }
        Ok(None)
    }
}

/// Dispositivi di una risorsa che ne raggruppa più di uno. Chiama `add` per ogni canale verso un driver
/// pronto e restituisce quanti dispositivi esistono.
pub fn read_group(group: Handle, mut add: impl FnMut(Channel)) -> u8 {
    let group = Channel(group);
    let mut count = 0;
    let mut data = [0; 1];
    // I messaggi sono già tutti in coda.
    while let Ok(received) = group.receive(&mut data, NOW)
        && (received.protocol, received.kind, received.length) == (PROTOCOL, GROUP, 1)
    {
        [count] = data;
        for channel in received.handles.into_iter().flatten() {
            add(Channel(channel));
        }
    }
    count
}

fn message(kind: u32, data: &[u8]) -> Message<'_> {
    Message {
        protocol: PROTOCOL,
        kind,
        data,
        ..Message::default()
    }
}

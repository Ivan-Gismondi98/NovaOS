//! Base comune dei driver isolati.
//!
//! Un driver realizza [`Driver`] e chiama [`run`], che riceve il dispositivo dal gestore, risponde ai
//! controlli e consegna le richieste dei client, una alla volta. Dopo un errore il programma termina:
//! il kernel ripristina il dispositivo e il gestore avvia un nuovo driver.

#![no_std]

mod group;
mod shelf;
pub mod virtio;

pub use group::Group;
pub use shelf::{MAX_STATE, Saved};

use core::iter;
use core::time::Duration;

use nova_driver_manifest::{CLIENT, DEVICE, PING, PONG, PROTOCOL, READY, SUSPEND};
use nova_rt::device::{Control, Device};
use nova_rt::ipc::{Channel, Handle, Message, Received, SHORT_WAIT, wait};
use nova_rt::{CallError, MAX_HANDLES};

/// Per un driver USB sono, per esempio, tastiera, mouse, avvisi, quattro dischi e i volumi in uso. Il posto di chi ha
/// appena finito si libera solo dopo un giro, quindi ne serve qualcuno in più.
pub const MAX_CLIENTS: usize = 16;
pub const MAX_EVENTS: usize = SHORT_WAIT - 1 - MAX_CLIENTS;
/// Byte di una richiesta o di una risposta.
pub const MAX_MESSAGE: usize = 1024;
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Codice di uscita dopo un errore del dispositivo.
const FAILURE: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Il kernel ha rifiutato una richiesta.
    Call(CallError),
    /// Il dispositivo non funziona come previsto.
    Device(nova_virtio::Error),
    /// Il dispositivo non si può usare, per il motivo indicato.
    Unusable(&'static str),
    /// Il dispositivo non ha risposto in tempo.
    TimedOut,
    /// Il gestore non ha seguito il protocollo.
    Protocol,
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

impl From<nova_virtio::Error> for Error {
    fn from(error: nova_virtio::Error) -> Self {
        Self::Device(error)
    }
}

/// Richiesta di un client. I dati sono all'inizio dello spazio ricevuto da [`Driver::handle`].
#[derive(Debug)]
pub struct Request {
    /// Posto del client, inferiore a [`MAX_CLIENTS`]. Resta suo fino a [`Driver::disconnect`].
    pub client: usize,
    pub protocol: u32,
    pub kind: u32,
    pub length: usize,
    pub handles: [Option<Handle>; MAX_HANDLES],
    /// Posto libero, che la risposta può assegnare a un nuovo client.
    pub free: Option<usize>,
}

/// Risposta a un client. I dati sono all'inizio dello spazio ricevuto da [`Driver::handle`].
#[derive(Debug)]
pub struct Reply {
    pub kind: u32,
    pub length: usize,
    /// Consegna un canale nuovo, come primo handle. Il suo client occupa [`Request::free`].
    pub share: bool,
    pub handles: [Option<Handle>; MAX_HANDLES],
    /// La risposta arriverà con [`Driver::next_action`]. Fino ad allora il client non viene ascoltato, e il resto di
    /// questo valore non conta.
    pub is_later: bool,
}

/// Azione che non segue subito una richiesta.
#[derive(Debug)]
pub enum Action {
    /// Risposta senza dati a un client che la attende, vedere [`Reply::is_later`].
    Reply(usize, Reply),
    /// Chiude il canale di un client.
    Close(usize),
}

impl Reply {
    /// Risposta senza dati né handle.
    #[must_use]
    pub fn new(kind: u32) -> Self {
        Self {
            kind,
            length: 0,
            share: false,
            handles: Default::default(),
            is_later: false,
        }
    }

    /// Il client riceverà la risposta più tardi.
    #[must_use]
    pub fn later() -> Self {
        Self {
            is_later: true,
            ..Self::new(0)
        }
    }
}

pub trait Driver: Sized {
    /// Protocollo delle richieste dei client.
    const PROTOCOL: u32;

    /// Vero se il client può usare questo protocollo. Altrimenti il suo canale si chiude.
    fn accepts(&self, _client: usize, protocol: u32) -> bool {
        protocol == Self::PROTOCOL
    }

    /// Prepara il dispositivo.
    fn start(control: Control) -> Result<Self, Error>;

    /// Esegue una richiesta. `buffer` ne contiene i dati e riceve quelli della risposta.
    ///
    /// Una richiesta errata riceve una risposta che lo indica: un errore di questa funzione significa
    /// che il dispositivo non è più affidabile.
    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error>;

    /// Il client non c'è più e il suo posto può passare a un altro.
    fn disconnect(&mut self, _client: usize) -> Result<(), Error> {
        Ok(())
    }

    /// Il computer sta per sospendersi: ciò che serve per ritrovare questo client al risveglio, quando il dispositivo
    /// avrà perso ogni impostazione. Con `None` il canale si chiude, e chi lo usa ne chiede un altro.
    fn save(&mut self, _client: usize) -> Option<Saved> {
        None
    }

    /// Prima di [`Self::save`] conclude il lavoro in sospeso.
    fn suspend(&mut self) -> Result<(), Error> {
        Ok(())
    }

    /// Al risveglio ritrova un client conservato con [`Self::save`]. Falso se non è possibile.
    fn restore(&mut self, _client: usize, _saved: Saved) -> Result<bool, Error> {
        Ok(false)
    }

    /// Oggetti da attendere, oltre alle richieste: al massimo [`MAX_EVENTS`].
    fn events(&self) -> impl Iterator<Item = &Handle> {
        iter::empty()
    }

    /// È stato segnalato l'oggetto di [`Self::events`] in quella posizione. Gli altri possono esserlo già, e
    /// allora la prossima attesa finisce subito.
    fn signaled(&mut self, _event: usize) {}

    /// Istante in cui serve [`Self::update`] anche se nel frattempo non accade nulla.
    fn deadline(&self) -> Option<Duration> {
        None
    }

    /// Dopo ogni attesa, qualunque ne sia il motivo, esegue il lavoro indipendente dalle richieste.
    /// Non deve durare a lungo, perché le richieste attendono.
    fn update(&mut self) -> Result<(), Error> {
        Ok(())
    }

    /// Dopo [`Self::update`], la prossima azione da eseguire.
    fn next_action(&mut self) -> Option<Action> {
        None
    }
}

/// Esegue il driver. `manager` è il numero dell'handle ricevuto all'avvio.
pub fn run<D: Driver>(manager: u64) -> ! {
    let Some(manager) = Handle::from_raw(manager) else {
        panic!("canale del gestore assente");
    };
    match serve::<D>(&Channel(manager)) {
        Ok(()) => nova_rt::exit(0),
        Err(error) => {
            // Il messaggio serve a capire: se non si può scrivere conta comunque l'uscita.
            let _ = nova_rt::log_format(format_args!("Driver interrotto: {error:?}"));
            nova_rt::exit(FAILURE)
        }
    }
}

/// Lavora finché il gestore non chiude il canale.
fn serve<D: Driver>(manager: &Channel) -> Result<(), Error> {
    let received = manager.receive(&mut [], None)?;
    let (PROTOCOL, DEVICE, [Some(device), shelf, ..]) =
        (received.protocol, received.kind, received.handles)
    else {
        return Err(Error::Protocol);
    };
    let mut driver = D::start(Device(device).open()?)?;
    let mut clients = [const { None::<Channel> }; MAX_CLIENTS];
    if let Some(shelf) = shelf {
        shelf::restore(&mut driver, &mut clients, &Channel(shelf))?;
    }
    manager.send(&mut message(READY), None)?;

    // Protocollo della richiesta a cui rispondere più tardi.
    let mut pending = [None::<u32>; MAX_CLIENTS];
    let mut buffer = [0; MAX_MESSAGE];
    loop {
        let mut handles = [&manager.0; SHORT_WAIT];
        let mut count = 1;
        for (client, pending) in clients.iter().zip(&pending) {
            if let (Some(client), None) = (client, pending) {
                handles[count] = &client.0;
                count += 1;
            }
        }
        let events = count;
        for handle in driver.events().take(MAX_EVENTS) {
            handles[count] = handle;
            count += 1;
        }
        let deadline = driver.deadline();
        let timeout = deadline.map(|deadline| deadline.saturating_sub(nova_rt::now()));
        match wait(&handles[..count], timeout) {
            Ok(ready) => {
                if let Some(event) = ready.checked_sub(events) {
                    driver.signaled(event);
                }
            }
            Err(CallError::TimedOut) => {}
            Err(error) => return Err(error.into()),
        }
        driver.update()?;
        while let Some(action) = driver.next_action() {
            let (index, is_kept) = match action {
                Action::Close(index) => (index, false),
                Action::Reply(index, reply) => {
                    let mut message = Message {
                        protocol: pending[index].unwrap_or(D::PROTOCOL),
                        kind: reply.kind,
                        handles: reply.handles,
                        ..Message::default()
                    };
                    let client = clients[index].as_ref();
                    let is_sent =
                        client.is_some_and(|client| client.send(&mut message, NOW).is_ok());
                    (index, is_sent)
                }
            };
            pending[index] = None;
            if !is_kept && clients[index].take().is_some() {
                driver.disconnect(index)?;
            }
        }

        match manager.receive(&mut buffer, NOW) {
            Ok(Received {
                protocol: PROTOCOL,
                kind: SUSPEND,
                handles: [shelf, ..],
                ..
            }) => {
                driver.suspend()?;
                return match shelf {
                    Some(shelf) => shelf::save(&mut driver, &mut clients, &Channel(shelf)),
                    None => Ok(()),
                };
            }
            Ok(received) => answer_manager(manager, received, &mut clients)?,
            Err(CallError::TimedOut) => {}
            Err(CallError::Closed) => return Ok(()),
            Err(error) => return Err(error.into()),
        }
        for index in 0..MAX_CLIENTS {
            let free = clients.iter().position(Option::is_none);
            let (Some(client), None) = (&clients[index], pending[index]) else {
                continue;
            };
            let request = match client.receive(&mut buffer, NOW) {
                Ok(request) if driver.accepts(index, request.protocol) => request,
                Err(CallError::TimedOut) => continue,
                // Chiuso, oppure non segue il protocollo.
                _ => {
                    clients[index] = None;
                    driver.disconnect(index)?;
                    continue;
                }
            };
            let protocol = request.protocol;
            let request = Request {
                client: index,
                protocol,
                kind: request.kind,
                length: request.length,
                handles: request.handles,
                free,
            };
            let reply = driver.handle(request, &mut buffer)?;
            if reply.is_later {
                pending[index] = Some(protocol);
                continue;
            }
            let shared = free.filter(|_| reply.share);
            // Se il canale non si può creare, chi lo ha chiesto riceve una risposta senza handle.
            let pair = shared.and_then(|_| Channel::pair().ok());
            let (near, far) = pair.map(|[near, far]| (near, far.0)).unzip();
            let mut reply = Message {
                protocol,
                kind: reply.kind,
                data: &buffer[..reply.length],
                handles: reply.handles,
            };
            if shared.is_some() {
                reply.handles[0] = far;
            }
            // Un client che non legge le risposte non deve fermare gli altri.
            let sent = client.send(&mut reply, NOW).is_ok();
            if let Some(shared) = shared {
                clients[shared] = near.filter(|_| sent);
                if clients[shared].is_none() {
                    driver.disconnect(shared)?;
                }
            }
            if !sent {
                clients[index] = None;
                driver.disconnect(index)?;
            }
        }
    }
}

fn answer_manager(
    manager: &Channel,
    received: Received,
    clients: &mut [Option<Channel>],
) -> Result<(), Error> {
    match (received.protocol, received.kind, received.handles) {
        (PROTOCOL, PING, _) => manager.send(&mut message(PONG), NOW)?,
        (PROTOCOL, CLIENT, [Some(client), ..]) => {
            // Senza posto il canale si chiude e il client lo viene a sapere.
            if let Some(slot) = clients.iter_mut().find(|slot| slot.is_none()) {
                *slot = Some(Channel(client));
            }
        }
        _ => {}
    }
    Ok(())
}

fn message(kind: u32) -> Message<'static> {
    Message {
        protocol: PROTOCOL,
        kind,
        ..Message::default()
    }
}

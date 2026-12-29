//! Base comune dei servizi avviati dal gestore dei servizi.
//!
//! Un servizio realizza [`Service`] e chiama [`run`], che ne riceve le risorse, risponde ai controlli
//! e consegna le richieste dei client, una alla volta. [`Manager`] dà accesso ai servizi da cui dipende
//! e [`Audit`] al registro delle operazioni. Dopo un errore il programma termina e il gestore
//! lo riavvia.
//!
//! Un servizio che non risponde a ogni richiesta, o che riceve handle, usa [`Manager`] da solo.

#![no_std]

mod audit;
mod manager;

use core::fmt::Debug;
use core::iter;
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message, SHORT_WAIT, wait};
use nova_rt::{CallError, MAX_HANDLES};

pub use audit::Audit;
pub use manager::{Manager, NewClient, read_group};

pub const MAX_CLIENTS: usize = 15;
pub const MAX_EVENTS: usize = SHORT_WAIT - 1 - MAX_CLIENTS;
/// Byte di una richiesta o di una risposta.
pub const MAX_MESSAGE: usize = 1024;
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Codice di uscita dopo un errore.
const FAILURE: u32 = 1;

/// Risorse consegnate all'avvio, nell'ordine della dichiarazione.
pub type Resources = [Option<Handle>; MAX_HANDLES];

/// Richiesta di un client. I dati sono all'inizio dello spazio ricevuto da [`Service::handle`].
#[derive(Debug)]
pub struct Request {
    pub kind: u32,
    pub length: usize,
    /// Quelli che il client ha inviato, che possono non essere ciò che dice.
    pub handles: [Option<Handle>; MAX_HANDLES],
}

/// Risposta a un client. I dati sono all'inizio dello spazio ricevuto da [`Service::handle`].
#[derive(Debug)]
pub struct Reply<C> {
    pub kind: u32,
    pub length: usize,
    /// Consegna un canale nuovo, come primo handle, che appartiene al client indicato. Se non c'è posto
    /// la risposta parte senza canale e per il client si chiama [`Service::disconnect`].
    pub share: Option<C>,
    pub handles: [Option<Handle>; MAX_HANDLES],
}

impl<C> Reply<C> {
    /// Risposta senza dati né handle.
    #[must_use]
    pub fn new(kind: u32) -> Self {
        Self {
            kind,
            length: 0,
            share: None,
            handles: Default::default(),
        }
    }
}

pub trait Service: Sized {
    /// Protocollo delle richieste dei client.
    const PROTOCOL: u32;
    /// Vero se la dichiarazione prevede delle cartelle.
    const HAS_RESOURCES: bool;
    /// Ciò che il servizio ricorda di ogni canale.
    type Client;
    type Error: Debug;

    fn start(manager: &mut Manager, resources: Resources) -> Result<Self, Self::Error>;

    /// Accetta un client collegato dal gestore, che ne garantisce il nome: è quello di un servizio,
    /// oppure è vuoto per chi ha avviato il gestore. Con `None` il canale si chiude.
    fn connect(&mut self, name: &str) -> Option<Self::Client>;

    /// Esegue una richiesta. `buffer` ne contiene i dati e riceve quelli della risposta.
    ///
    /// Una richiesta errata riceve una risposta che lo indica: un errore di questa funzione significa
    /// che il servizio deve ripartire.
    fn handle(
        &mut self,
        manager: &mut Manager,
        client: &mut Self::Client,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Self::Client>, Self::Error>;

    /// Il client ha chiuso il canale o non segue il protocollo.
    fn disconnect(&mut self, _client: Self::Client) {}

    /// Oggetti da attendere, oltre alle richieste: al massimo [`MAX_EVENTS`].
    fn events(&self) -> impl Iterator<Item = &Handle> {
        iter::empty()
    }

    /// Uno degli oggetti di [`Self::events`], indicato dalla sua posizione, ha concluso l'attesa. Se è un evento, il
    /// segnale è già consumato. Segue sempre [`Self::update`].
    fn signaled(&mut self, _event: usize) {}

    /// Vero se servono di nuovo le risorse, per esempio perché un dispositivo si è interrotto. Arrivano poi
    /// con [`Self::renew`]. Si controlla dopo ogni [`Self::update`].
    fn needs_resources(&mut self) -> bool {
        false
    }

    /// Risorse chieste con [`Self::needs_resources`]: quelle disponibili ora, anche nessuna.
    fn renew(&mut self, _resources: Resources) {}

    /// Tempo massimo prima della prossima chiamata a [`Self::update`], se non succede altro.
    fn timeout(&mut self) -> Option<Duration> {
        None
    }

    /// Chiamata dopo ogni attesa, qualunque ne sia il motivo, compresi i controlli periodici del
    /// gestore. Non deve durare a lungo, perché le richieste attendono.
    fn update(&mut self, _manager: &mut Manager) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[derive(Debug)]
enum Error<E> {
    /// Il kernel ha rifiutato una richiesta.
    Call(#[expect(dead_code, reason = "compare nel registro")] CallError),
    Service(E),
    /// Il gestore non ha seguito il protocollo.
    Protocol,
}

impl<E> From<CallError> for Error<E> {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

struct Client<C> {
    channel: Channel,
    state: C,
}

/// Esegue il servizio. `manager` è il numero dell'handle ricevuto all'avvio.
pub fn run<S: Service>(manager: u64) -> ! {
    let Some(manager) = Handle::from_raw(manager) else {
        panic!("canale del gestore assente");
    };
    match serve::<S>(&mut Manager::new(Channel(manager))) {
        Ok(()) => nova_rt::exit(0),
        Err(error) => {
            // Il messaggio serve a capire: se non si può scrivere conta comunque l'uscita.
            let _ = nova_rt::log_format(format_args!("Servizio interrotto: {error:?}"));
            nova_rt::exit(FAILURE)
        }
    }
}

/// Lavora finché il gestore non chiude il canale.
fn serve<S: Service>(manager: &mut Manager) -> Result<(), Error<S::Error>> {
    let mut resources = [const { None }; MAX_HANDLES];
    if S::HAS_RESOURCES {
        resources = manager.first_resources()?.ok_or(Error::Protocol)?;
    }
    let mut service = S::start(manager, resources).map_err(Error::Service)?;
    manager.announce()?;

    let mut clients = [const { None::<Client<S::Client>> }; MAX_CLIENTS];
    let mut buffer = [0; MAX_MESSAGE];
    loop {
        let timeout = if manager.has_news() {
            NOW
        } else {
            service.timeout()
        };
        let mut handles = [&manager.channel().0; SHORT_WAIT];
        let mut count = 1;
        let first_event = 1 + clients.iter().flatten().count();
        let channels = clients.iter().flatten().map(|client| &client.channel.0);
        for handle in channels.chain(service.events().take(MAX_EVENTS)) {
            handles[count] = handle;
            count += 1;
        }
        match wait(&handles[..count], timeout) {
            Ok(index) if index >= first_event => service.signaled(index - first_event),
            Ok(_) | Err(CallError::TimedOut) => {}
            Err(error) => return Err(error.into()),
        }

        if !manager.answer()? {
            return Ok(());
        }
        while let Some(new) = manager.take_client() {
            add(&mut service, &mut clients, new);
        }
        if let Some(resources) = manager.take_resources() {
            service.renew(resources);
        }
        service.update(manager).map_err(Error::Service)?;
        if service.needs_resources() {
            manager.ask_resources();
        }
        for index in 0..MAX_CLIENTS {
            let Some(client) = &mut clients[index] else {
                continue;
            };
            let request = match client.channel.receive(&mut buffer, NOW) {
                Ok(request) if request.protocol == S::PROTOCOL => Request {
                    kind: request.kind,
                    length: request.length,
                    handles: request.handles,
                },
                Err(CallError::TimedOut) => continue,
                // Chiuso, oppure non segue il protocollo.
                _ => {
                    disconnect(&mut service, &mut clients[index]);
                    continue;
                }
            };
            let reply = service
                .handle(manager, &mut client.state, request, &mut buffer)
                .map_err(Error::Service)?;
            let Reply {
                kind,
                length,
                share,
                mut handles,
            } = reply;
            // Il posto si trova prima di rispondere, così il canale consegnato funziona sempre.
            let free = clients.iter().position(Option::is_none);
            let shared = share.and_then(|state| {
                let place = free.and_then(|free| Some((free, Channel::pair().ok()?)));
                let Some((free, [channel, far])) = place else {
                    service.disconnect(state);
                    return None;
                };
                clients[free] = Some(Client { channel, state });
                Some((free, far.0))
            });
            let shared = shared.map(|(shared, handle)| {
                handles[0] = Some(handle);
                shared
            });
            let mut reply = Message {
                protocol: S::PROTOCOL,
                kind,
                data: &buffer[..length],
                handles,
            };
            // Un client che non legge le risposte non deve fermare gli altri.
            let sent = clients[index]
                .as_ref()
                .is_some_and(|client| client.channel.send(&mut reply, NOW).is_ok());
            buffer.fill(0);
            if !sent {
                disconnect(&mut service, &mut clients[index]);
                if let Some(shared) = shared {
                    disconnect(&mut service, &mut clients[shared]);
                }
            }
        }
    }
}

fn disconnect<S: Service>(service: &mut S, slot: &mut Option<Client<S::Client>>) {
    if let Some(client) = slot.take() {
        service.disconnect(client.state);
    }
}

/// Senza posto il canale si chiude e il client lo viene a sapere.
fn add<S: Service>(service: &mut S, clients: &mut [Option<Client<S::Client>>], new: NewClient) {
    if let Some(slot) = clients.iter_mut().find(|slot| slot.is_none())
        && let Some(state) = service.connect(new.name())
    {
        *slot = Some(Client {
            channel: new.channel,
            state,
        });
    }
}

//! Base comune dei servizi avviati dal gestore dei servizi.
//!
//! Un servizio realizza [`Service`] e chiama [`run`], che ne riceve le risorse, risponde ai controlli
//! e consegna le richieste dei client, una alla volta. [`Manager`] dà accesso ai servizi da cui dipende
//! e [`Audit`] al registro delle operazioni. Dopo un errore il programma termina e il gestore
//! lo riavvia.

#![no_std]

mod audit;
mod manager;

use core::fmt::Debug;
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::{CallError, MAX_HANDLES};
use nova_supervision::{PROTOCOL, RESOURCES};

pub use audit::Audit;
pub use manager::Manager;
use manager::NewClient;

/// Un'attesa accetta 16 oggetti, compreso il canale del gestore.
pub const MAX_CLIENTS: usize = 15;
/// Byte di una richiesta o di una risposta.
pub const MAX_MESSAGE: usize = 1024;
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Codice di uscita dopo un errore.
const FAILURE: u32 = 1;

/// Risorse consegnate all'avvio, nell'ordine della dichiarazione.
pub type Resources = [Option<Handle>; MAX_HANDLES];

/// Richiesta di un client. I dati sono all'inizio dello spazio ricevuto da [`Service::handle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub kind: u32,
    pub length: usize,
}

/// Risposta a un client. I dati sono all'inizio dello spazio ricevuto da [`Service::handle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply<C> {
    pub kind: u32,
    pub length: usize,
    /// Consegna un canale nuovo, che appartiene al client indicato. Se non c'è posto la risposta parte
    /// senza canale.
    pub share: Option<C>,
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

    /// Chiamata a ogni richiesta e a ogni controllo periodico del gestore, per ciò che scade.
    fn update(&mut self) {}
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
        let received = manager.channel().receive(&mut [], None)?;
        if (received.protocol, received.kind) != (PROTOCOL, RESOURCES) {
            return Err(Error::Protocol);
        }
        resources = received.handles;
    }
    let mut service = S::start(manager, resources).map_err(Error::Service)?;
    manager.announce()?;

    let mut clients = [const { None::<Client<S::Client>> }; MAX_CLIENTS];
    let mut buffer = [0; MAX_MESSAGE];
    loop {
        let mut handles = [&manager.channel().0; 1 + MAX_CLIENTS];
        let mut count = 1;
        for client in clients.iter().flatten() {
            handles[count] = &client.channel.0;
            count += 1;
        }
        wait(&handles[..count], None)?;

        if !manager.answer()? {
            return Ok(());
        }
        while let Some(new) = manager.take_client() {
            add(&mut service, &mut clients, new);
        }
        service.update();
        for index in 0..MAX_CLIENTS {
            let Some(client) = &mut clients[index] else {
                continue;
            };
            let request = match client.channel.receive(&mut buffer, NOW) {
                Ok(request) if request.protocol == S::PROTOCOL => Request {
                    kind: request.kind,
                    length: request.length,
                },
                Err(CallError::TimedOut) => continue,
                // Chiuso, oppure non segue il protocollo.
                _ => {
                    clients[index] = None;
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
            } = reply;
            // Il posto si trova prima di rispondere, così il canale consegnato funziona sempre.
            let free = clients.iter().position(Option::is_none);
            let shared = share.zip(free).and_then(|(state, free)| {
                let [channel, far] = Channel::pair().ok()?;
                clients[free] = Some(Client { channel, state });
                Some((free, far.0))
            });
            let (shared, handle) = shared.unzip();
            let mut reply = Message {
                protocol: S::PROTOCOL,
                kind,
                data: &buffer[..length],
                handles: [handle, None, None, None],
            };
            // Un client che non legge le risposte non deve fermare gli altri.
            let sent = clients[index]
                .as_ref()
                .is_some_and(|client| client.channel.send(&mut reply, NOW).is_ok());
            buffer.fill(0);
            if !sent {
                clients[index] = None;
                if let Some(shared) = shared {
                    clients[shared] = None;
                }
            }
        }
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

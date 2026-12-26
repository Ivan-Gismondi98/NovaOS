//! Base comune dei servizi avviati dal gestore dei servizi.
//!
//! Un servizio realizza [`Service`] e chiama [`run`], che ne riceve le risorse, risponde ai controlli
//! e consegna le richieste dei client, una alla volta. Dopo un errore il programma termina e il gestore
//! lo riavvia.

#![no_std]

use core::fmt::Debug;
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::{CallError, MAX_HANDLES};
use nova_supervision::{CLIENT, MAX_NAME, PING, PONG, PROTOCOL, READY, RESOURCES};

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
#[derive(Debug)]
pub struct Request<'a> {
    /// Nome del servizio che la invia, garantito dal gestore. È vuoto per chi ha avviato il gestore.
    pub client: &'a str,
    pub kind: u32,
    pub length: usize,
}

/// Risposta a un client. I dati sono all'inizio dello spazio ricevuto da [`Service::handle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply {
    pub kind: u32,
    pub length: usize,
}

pub trait Service: Sized {
    /// Protocollo delle richieste dei client.
    const PROTOCOL: u32;
    /// Vero se la dichiarazione prevede delle cartelle.
    const HAS_RESOURCES: bool;
    type Error: Debug;

    fn start(resources: Resources) -> Result<Self, Self::Error>;

    /// Esegue una richiesta. `buffer` ne contiene i dati e riceve quelli della risposta.
    ///
    /// Una richiesta errata riceve una risposta che lo indica: un errore di questa funzione significa
    /// che il servizio deve ripartire.
    fn handle(
        &mut self,
        request: Request<'_>,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply, Self::Error>;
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

struct Client {
    channel: Channel,
    name: [u8; MAX_NAME],
    length: usize,
}

impl Client {
    fn name(&self) -> &str {
        str::from_utf8(&self.name[..self.length]).unwrap_or_default()
    }
}

/// Esegue il servizio. `manager` è il numero dell'handle ricevuto all'avvio.
pub fn run<S: Service>(manager: u64) -> ! {
    let Some(manager) = Handle::from_raw(manager) else {
        panic!("canale del gestore assente");
    };
    match serve::<S>(&Channel(manager)) {
        Ok(()) => nova_rt::exit(0),
        Err(error) => {
            // Il messaggio serve a capire: se non si può scrivere conta comunque l'uscita.
            let _ = nova_rt::log_format(format_args!("Servizio interrotto: {error:?}"));
            nova_rt::exit(FAILURE)
        }
    }
}

/// Lavora finché il gestore non chiude il canale.
fn serve<S: Service>(manager: &Channel) -> Result<(), Error<S::Error>> {
    let mut resources = [const { None }; MAX_HANDLES];
    if S::HAS_RESOURCES {
        let received = manager.receive(&mut [], None)?;
        if (received.protocol, received.kind) != (PROTOCOL, RESOURCES) {
            return Err(Error::Protocol);
        }
        resources = received.handles;
    }
    let mut service = S::start(resources).map_err(Error::Service)?;
    manager.send(&mut message(READY), None)?;

    let mut clients = [const { None::<Client> }; MAX_CLIENTS];
    let mut buffer = [0; MAX_MESSAGE];
    loop {
        let mut handles = [&manager.0; 1 + MAX_CLIENTS];
        let mut count = 1;
        for client in clients.iter().flatten() {
            handles[count] = &client.channel.0;
            count += 1;
        }
        wait(&handles[..count], None)?;

        if !answer_manager(manager, &mut clients)? {
            return Ok(());
        }
        for slot in &mut clients {
            let Some(client) = slot else {
                continue;
            };
            let request = match client.channel.receive(&mut buffer, NOW) {
                Ok(request) if request.protocol == S::PROTOCOL => Request {
                    client: client.name(),
                    kind: request.kind,
                    length: request.length,
                },
                Err(CallError::TimedOut) => continue,
                // Chiuso, oppure non segue il protocollo.
                _ => {
                    *slot = None;
                    continue;
                }
            };
            let reply = service
                .handle(request, &mut buffer)
                .map_err(Error::Service)?;
            let mut reply = Message {
                protocol: S::PROTOCOL,
                kind: reply.kind,
                data: &buffer[..reply.length],
                ..Message::default()
            };
            // Un client che non legge le risposte non deve fermare gli altri.
            if client.channel.send(&mut reply, NOW).is_err() {
                *slot = None;
            }
        }
    }
}

/// Legge al massimo un messaggio del gestore. Falso se il canale è chiuso.
fn answer_manager(manager: &Channel, clients: &mut [Option<Client>]) -> Result<bool, CallError> {
    let mut name = [0; MAX_NAME];
    let received = match manager.receive(&mut name, NOW) {
        Ok(received) => received,
        Err(CallError::TimedOut) => return Ok(true),
        Err(CallError::Closed) => return Ok(false),
        Err(error) => return Err(error),
    };
    match (received.protocol, received.kind, received.handles) {
        (PROTOCOL, PING, _) => match manager.send(&mut message(PONG), NOW) {
            Err(CallError::Closed) => return Ok(false),
            result => result?,
        },
        (PROTOCOL, CLIENT, [Some(channel), ..]) => {
            // Senza posto il canale si chiude e il client lo viene a sapere.
            if let Some(slot) = clients.iter_mut().find(|slot| slot.is_none()) {
                *slot = Some(Client {
                    channel: Channel(channel),
                    name,
                    length: received.length,
                });
            }
        }
        _ => {}
    }
    Ok(true)
}

fn message(kind: u32) -> Message<'static> {
    Message {
        protocol: PROTOCOL,
        kind,
        ..Message::default()
    }
}

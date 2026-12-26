use alloc::boxed::Box;
use alloc::vec::Vec;
use core::mem;
use core::net::SocketAddrV4;
use core::time::Duration;

use nova_ethernet::{Broken, MAX_PACKET};
use nova_ethernet_port::{Interface, InterfaceError, Port};
use nova_net_protocol::{
    ADDRESS_LENGTH, Addresses, MAX_LENGTH, PROTOCOL, Refusal, Request as Question, Status,
    encode_address, reply,
};
use nova_net_stack::{Link, Query, Refusal as StackRefusal, Stack};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle, Message};
use nova_service::{MAX_MESSAGE, Reply, Request, Resources};

use crate::connection::{CHUNK, Connection};

/// Connessioni aperte, in tutto e per ogni client. Il kernel concede 64 oggetti a processo e ciascuna
/// ne usa tre.
const MAX_CONNECTIONS: usize = 16;
const MAX_PER_CLIENT: usize = 8;
/// Nomi in corso di traduzione, in tutto e per ogni client.
const MAX_LOOKUPS: usize = 8;
const MAX_LOOKUPS_PER_CLIENT: usize = 4;

/// Errori dopo i quali il servizio deve ripartire.
#[derive(Debug)]
pub(crate) enum Problem {
    /// Il driver non c'è, si è fermato o non segue il protocollo.
    Card,
    /// Il kernel ha rifiutato una richiesta.
    Call(#[expect(dead_code, reason = "compare nel registro")] CallError),
}

impl From<CallError> for Problem {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

impl From<InterfaceError> for Problem {
    fn from(_: InterfaceError) -> Self {
        Self::Card
    }
}

impl From<Broken> for Problem {
    fn from(_: Broken) -> Self {
        Self::Card
    }
}

/// Client collegato, riconosciuto da un numero mai riutilizzato.
#[derive(Debug)]
pub(crate) struct Client(u64);

/// Porta della scheda. I protocolli non prevedono errori: il primo si conserva e poi non passa più
/// nulla.
struct Card {
    port: Port,
    broken: bool,
}

impl Link for Card {
    fn has_room(&self) -> bool {
        // Con un errore i pacchetti si perdono, e il servizio si ferma appena se ne accorge.
        self.broken || self.port.has_room().unwrap_or(true)
    }

    fn send(&mut self, packet: &[u8]) {
        self.broken |= self.port.send(packet).is_err();
    }

    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Option<usize> {
        if self.broken {
            return None;
        }
        let received = self.port.receive(target);
        self.broken |= received.is_err();
        received.ok().flatten()
    }
}

struct Lookup {
    /// Numero del client.
    client: u64,
    query: Query,
    /// Riceve l'esito.
    channel: Channel,
}

/// Il driver può non aver ancora notato la fine del servizio precedente.
fn open_port(interface: &Interface) -> Result<Port, Problem> {
    let end = nova_rt::now() + Duration::from_secs(1);
    loop {
        match interface.open() {
            Err(InterfaceError::Busy) if nova_rt::now() < end => {
                nova_rt::sleep(Duration::from_millis(5))?;
            }
            port => return Ok(port?),
        }
    }
}

pub(crate) struct Network {
    interface: Interface,
    card: Card,
    stack: Stack,
    connections: Vec<Connection>,
    lookups: Vec<Lookup>,
    /// Segnalato da tutti i client: sapere quale non serve, perché le connessioni sono poche.
    wake: Event,
    buffer: Box<[u8; CHUNK]>,
    next_client: u64,
}

impl Network {
    pub(crate) fn open(card: Handle) -> Result<Self, Problem> {
        let interface = Interface::new(Channel(card));
        let address = interface.describe()?.address;
        if !address.is_unicast() {
            return Err(Problem::Card);
        }
        let port = open_port(&interface)?;
        let mut card = Card {
            port,
            broken: false,
        };
        let mut seed = [0; 32];
        nova_rt::random(&mut seed)?;
        let stack = Stack::new(address, seed, nova_rt::now(), &mut card);
        Ok(Self {
            interface,
            card,
            stack,
            connections: Vec::new(),
            lookups: Vec::new(),
            wake: Event::new()?,
            buffer: Box::new([0; CHUNK]),
            next_client: 0,
        })
    }

    pub(crate) fn objects(&self) -> [&Handle; 3] {
        [
            &self.interface.channel().0,
            self.card.port.event(),
            &self.wake.0,
        ]
    }

    pub(crate) fn next_work(&mut self) -> Option<Duration> {
        let now = nova_rt::now();
        let stack = self.stack.next_poll(now, &self.card);
        let connections = self.connections.iter();
        let ends = connections.filter_map(|connection| connection.time_left(now));
        ends.chain(stack).min()
    }

    /// Elabora ciò che è arrivato dalla rete e dai programmi.
    pub(crate) fn work(&mut self) -> Result<(), Problem> {
        // Il driver non invia messaggi di sua iniziativa: quando si ferma il canale si chiude.
        let driver = self.interface.channel();
        if driver.receive(&mut [], Some(Duration::ZERO)).err() != Some(CallError::TimedOut) {
            return Err(Problem::Card);
        }
        let now = nova_rt::now();
        self.stack.poll(now, &mut self.card);
        self.answer_lookups();
        let mut index = 0;
        while index < self.connections.len() {
            let connection = &mut self.connections[index];
            if connection.work(now, &mut self.stack, &mut self.buffer) {
                index += 1;
            } else {
                self.connections.swap_remove(index).end(&mut self.stack);
            }
        }
        self.stack.poll(now, &mut self.card);
        self.card.port.notify()?;
        if self.card.broken {
            return Err(Problem::Card);
        }
        Ok(())
    }

    /// Consegna gli esiti delle traduzioni concluse.
    fn answer_lookups(&mut self) {
        for lookup in mem::take(&mut self.lookups) {
            let answer = match self.stack.answer(lookup.query) {
                Ok(answer) => answer.ok().and_then(Addresses::new),
                Err(query) => {
                    self.lookups.push(Lookup { query, ..lookup });
                    continue;
                }
            };
            let mut data = [0; MAX_LENGTH];
            let (kind, length) = if let Some(addresses) = answer {
                (reply::ADDRESSES, addresses.encode(&mut data))
            } else {
                data[0] = Refusal::NotFound as u8;
                (reply::REFUSED, 1)
            };
            let mut message = Message {
                protocol: PROTOCOL,
                kind,
                data: &data[..length],
                ..Message::default()
            };
            // Chi non attende più ha chiuso il canale.
            let _ = lookup.channel.send(&mut message, Some(Duration::ZERO));
        }
    }

    pub(crate) fn add_client(&mut self) -> Client {
        let client = Client(self.next_client);
        self.next_client += 1;
        client
    }

    /// Chiude le connessioni del client, dopo aver inviato i dati rimasti, e ne annulla le traduzioni.
    pub(crate) fn remove_client(&mut self, client: &Client) {
        let connections = self.connections.iter_mut();
        for connection in connections.filter(|connection| connection.client == client.0) {
            connection.abandon();
        }
        for lookup in mem::take(&mut self.lookups) {
            if lookup.client == client.0 {
                self.stack.cancel(lookup.query);
            } else {
                self.lookups.push(lookup);
            }
        }
        // Le attese del ciclo principale non segnalano questa modifica.
        let _ = self.wake.signal();
    }

    pub(crate) fn answer(
        &mut self,
        client: &Client,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Reply<Client> {
        let refusal = match Question::decode(request.kind, &buffer[..request.length]) {
            Some(Question::Status) => {
                buffer[..Status::LENGTH].copy_from_slice(&self.status().encode());
                return Reply {
                    length: Status::LENGTH,
                    ..Reply::new(reply::STATUS)
                };
            }
            Some(Question::Connect(remote)) => match self.connect(client, remote) {
                Ok((handles, local)) => {
                    buffer[..ADDRESS_LENGTH].copy_from_slice(&encode_address(local));
                    return Reply {
                        length: ADDRESS_LENGTH,
                        handles,
                        ..Reply::new(reply::OPENED)
                    };
                }
                Err(refusal) => refusal,
            },
            Some(Question::Resolve(name)) => match self.resolve(client, name) {
                Ok(channel) => {
                    return Reply {
                        handles: [Some(channel.0), None, None, None],
                        ..Reply::new(reply::RESOLVING)
                    };
                }
                Err(refusal) => refusal,
            },
            Some(Question::Share) => {
                return Reply {
                    share: Some(self.add_client()),
                    ..Reply::new(reply::SHARED)
                };
            }
            None => Refusal::Request,
        };
        buffer[0] = refusal as u8;
        Reply {
            length: 1,
            ..Reply::new(reply::REFUSED)
        }
    }

    fn status(&self) -> Status {
        let configuration = self.stack.configuration();
        configuration.map_or_else(Status::default, |new| Status {
            address: Some((new.address, new.prefix)),
            router: new.router,
            name_servers: new.name_servers,
        })
    }

    /// Restituisce il canale su cui il programma riceverà l'esito.
    fn resolve(&mut self, client: &Client, name: &str) -> Result<Channel, Refusal> {
        let lookups = self.lookups.iter();
        let own = lookups.filter(|lookup| lookup.client == client.0);
        if self.lookups.len() >= MAX_LOOKUPS || own.count() >= MAX_LOOKUPS_PER_CLIENT {
            return Err(Refusal::Full);
        }
        let [channel, far] = Channel::pair().map_err(|_| Refusal::Full)?;
        let query = self.stack.resolve(name).map_err(|refusal| match refusal {
            StackRefusal::NoAddress => Refusal::NoAddress,
            StackRefusal::Full => Refusal::Full,
            _ => Refusal::Name,
        })?;
        self.lookups.push(Lookup {
            client: client.0,
            query,
            channel,
        });
        Ok(far)
    }

    /// Restituisce ciò che si consegna al programma e l'indirizzo locale.
    fn connect(
        &mut self,
        client: &Client,
        remote: SocketAddrV4,
    ) -> Result<(Resources, SocketAddrV4), Refusal> {
        let connections = self.connections.iter();
        let own = connections.filter(|connection| connection.client == client.0);
        if self.connections.len() >= MAX_CONNECTIONS || own.count() >= MAX_PER_CLIENT {
            return Err(Refusal::Full);
        }
        let inner = self
            .stack
            .connect(remote)
            .map_err(|refusal| match refusal {
                StackRefusal::NoAddress => Refusal::NoAddress,
                StackRefusal::Full => Refusal::Full,
                _ => Refusal::Address,
            })?;
        let local = self.stack.addresses(&inner).map(|[local, _]| local);
        match (Connection::share(&self.wake), local) {
            (Ok((shared, handles)), Some(local)) => {
                let connection = Connection::new(client.0, inner, shared);
                self.connections.push(connection);
                Ok((handles, local))
            }
            _ => {
                self.stack.abort(inner);
                Err(Refusal::Full)
            }
        }
    }
}

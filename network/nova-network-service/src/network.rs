use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::mem;
use core::net::SocketAddr;
use core::time::Duration;

use nova_ethernet::Link as Cable;
use nova_net_protocol::names::{Keys, Wanted};
use nova_net_protocol::{
    ADDRESS_LENGTH, Access, Addresses, MAX_LENGTH, PROTOCOL, Refusal, Request as Question, Status,
    encode_address, reply,
};
use nova_net_stack::{
    Connection as Inner, Listener as InnerListener, Query, Refusal as StackRefusal, Stack,
};
use nova_permissions_client::Profile;
use nova_permissions_client::firewall::{
    Direction, Firewall, Place, Router, Subject, Traffic, Transport,
};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle, Message};
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources};

use crate::card::{Card, Change};
use crate::connection::{CHUNK, Connection};
use crate::guard::Guard;
use crate::messages::Messages;
use crate::names::{Found, Names, Question as NameQuestion};
use crate::tunnel::Tunnel;

/// Connessioni e porte UDP aperte, in tutto e per ogni client. Il kernel concede 256 oggetti a processo e ciascuna
/// ne usa tre. Un client può dover attendere tutte le proprie insieme: al massimo 64 oggetti.
const MAX_CONNECTIONS: usize = 48;
const MAX_PER_CLIENT: usize = 32;
/// Nomi in corso di traduzione, in tutto e per ogni client.
const MAX_LOOKUPS: usize = 16;
const MAX_LOOKUPS_PER_CLIENT: usize = 8;
/// Porte in ascolto, in tutto e per ogni client. Il servizio attende anche sui loro canali.
const MAX_LISTENERS: usize = 8;
/// Pagine che bastano al servizio, come in `servizio.txt`. Le altre velocizzano le connessioni con i server lontani.
const PAGES: u64 = 3600;
/// Pagine che servono per un momento mentre la memoria di una connessione cresce, con un margine.
const SPARE_PAGES: u64 = 512;
const MAX_LISTENERS_PER_CLIENT: usize = 4;

/// Client a cui appartiene qualcosa.
#[derive(Clone, Debug)]
pub(crate) struct Owner {
    /// Mai riutilizzato.
    pub(crate) number: u64,
    /// `None` per una parte del sistema.
    application: Option<Rc<Subject>>,
}

/// Client collegato.
#[derive(Debug)]
pub struct Client {
    pub(crate) owner: Owner,
    pub(crate) access: Access,
    /// Il servizio della VPN. I canali che consegna ad altri non lo sono.
    pub(crate) is_vpn: bool,
    /// Il servizio che traduce i nomi con un server cifrato, come sopra.
    pub(crate) is_translator: bool,
}

/// Controlla il traffico di una porta.
pub(crate) struct Filter<'a> {
    guard: &'a Guard,
    owner: &'a Owner,
    transport: Transport,
    local: u16,
}

impl<'a> Filter<'a> {
    pub(crate) fn new(
        guard: &'a Guard,
        owner: &'a Owner,
        transport: Transport,
        local: u16,
    ) -> Self {
        Self {
            guard,
            owner,
            transport,
            local,
        }
    }

    /// La VPN porta a reti che nessuno ha dichiarato private.
    fn place(&self, stack: &Stack, remote: SocketAddr) -> Place {
        if stack.uses_tunnel(remote.ip()) {
            Place::Public
        } else {
            place(self.guard, stack)
        }
    }

    /// Vero se il traffico non deve passare. Quello di questo computer con sé stesso passa sempre.
    pub(crate) fn blocks(&self, stack: &Stack, direction: Direction, remote: SocketAddr) -> bool {
        let traffic = Traffic {
            application: self.owner.application.as_deref(),
            direction,
            place: self.place(stack, remote),
            transport: self.transport,
            remote,
            local: self.local,
        };
        !stack.is_own(remote.ip()) && self.guard.blocks(&traffic)
    }
}

/// Byte per velocizzare le connessioni, se il servizio può usare `limit` pagine.
fn shared_bytes(limit: u64) -> usize {
    let pages = limit.saturating_sub(PAGES + SPARE_PAGES);
    usize::try_from(pages * 4096).unwrap_or(usize::MAX)
}

/// Fiducia nella rete a cui il computer è collegato.
fn place(guard: &Guard, stack: &Stack) -> Place {
    let router = stack.router_address().map(|address| Router(address.0));
    let firewall = guard.firewall();
    firewall.map_or(Place::Public, |firewall| firewall.place(router))
}

/// Chi sta traducendo un nome.
enum Search {
    /// Il server indicato dalla rete, in chiaro.
    Plain(Query),
    Encrypted(NameQuestion),
}

struct Lookup {
    /// Numero del client.
    client: u64,
    search: Search,
    /// Riceve l'esito.
    channel: Channel,
}

struct Listener {
    owner: Owner,
    inner: InnerListener,
    /// Riceve le connessioni. Il client lo chiude quando non le vuole più.
    channel: Channel,
}

/// Consegna l'esito di una traduzione.
fn tell_lookup(channel: &Channel, answer: &Found) {
    let mut data = [0; MAX_LENGTH];
    let (kind, length) = match answer {
        Found::Addresses(Some(addresses)) => (reply::ADDRESSES, addresses.encode(&mut data)),
        Found::Keys(Some(keys)) => {
            let keys = keys.as_slice();
            data[..keys.len()].copy_from_slice(keys);
            (reply::KEYS, keys.len())
        }
        Found::Addresses(None) | Found::Keys(None) => {
            data[0] = Refusal::NotFound as u8;
            (reply::REFUSED, 1)
        }
    };
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data: &data[..length],
        ..Message::default()
    };
    // Chi non attende più ha chiuso il canale.
    let _ = channel.send(&mut message, Some(Duration::ZERO));
}

/// Client che vuole sapere quando cambia il cavo.
struct Watcher {
    /// Numero del client.
    client: u64,
    channel: Channel,
    /// Ultimo stato inviato.
    sent: Option<bool>,
}

pub struct Network {
    card: Card,
    /// Ultimo stato del cavo conosciuto. `None` finché non c'è mai stata una scheda.
    cable: Option<Cable>,
    stack: Stack,
    guard: Guard,
    /// Fiducia nella rete durante l'ultimo controllo.
    place: Place,
    connections: Vec<Connection>,
    messages: Vec<Messages>,
    tunnel: Tunnel,
    lookups: Vec<Lookup>,
    names: Names,
    listeners: Vec<Listener>,
    /// Uno per client.
    watchers: Vec<Watcher>,
    /// Segnalato da tutti i client: sapere quale non serve, perché le connessioni sono poche.
    wake: Event,
    buffer: Box<[u8; CHUNK]>,
    /// Vero se dopo l'ultimo trasferimento è arrivato altro, che i programmi non conoscono ancora.
    has_news: bool,
    next_client: u64,
}

impl Network {
    /// Senza una scheda i programmi di questo computer possono comunque comunicare tra loro.
    pub(crate) fn open(
        manager: &mut Manager,
        card: Option<Handle>,
        folder: Option<Handle>,
    ) -> Result<Self, CallError> {
        let mut card = Card::new(card, manager)?;
        let mut seed = [0; 32];
        nova_rt::random(&mut seed)?;
        let mut identifier = [0; 8];
        nova_rt::random(&mut identifier)?;
        let address = card.address();
        let mut stack = Stack::new(address, seed, identifier, nova_rt::now(), &mut card);
        stack.share(shared_bytes(nova_rt::process::own_usage()?.limit));
        let tunnel = Tunnel::open(folder, &mut stack);
        Ok(Self {
            cable: card.cable(),
            card,
            stack,
            guard: Guard::new(manager)?,
            place: Place::Public,
            connections: Vec::new(),
            messages: Vec::new(),
            tunnel,
            lookups: Vec::new(),
            names: Names::default(),
            listeners: Vec::new(),
            watchers: Vec::new(),
            wake: Event::new()?,
            buffer: Box::new([0; CHUNK]),
            has_news: false,
            next_client: 0,
        })
    }

    pub(crate) fn objects(&self) -> impl Iterator<Item = &Handle> {
        let listeners = self.listeners.iter();
        self.card
            .objects()
            .chain([&self.wake.0])
            .chain(self.guard.object())
            .chain(self.names.object())
            .chain(listeners.map(|listener| &listener.channel.0))
    }

    pub(crate) fn next_work(&mut self) -> Option<Duration> {
        if self.has_news || self.tunnel.has_work(&self.stack) {
            return Some(Duration::ZERO);
        }
        let now = nova_rt::now();
        let stack = self.stack.next_poll(now, &self.card);
        let connections = self.connections.iter();
        let ends = connections.filter_map(|connection| connection.time_left(now));
        let messages = self.messages.iter();
        let messages = messages.filter_map(|messages| messages.time_left(now, &mut self.stack));
        let guard = self.guard.time_left(now);
        let card = self.card.next_request(now);
        let lookups = self.lookups.iter();
        let names = lookups.filter_map(|lookup| match &lookup.search {
            Search::Encrypted(question) => Some(question.time_left(now)),
            Search::Plain(_) => None,
        });
        let others = stack
            .into_iter()
            .chain(guard)
            .chain(card)
            .chain(names.min());
        ends.chain(messages).chain(others).min()
    }

    /// Vero se è il momento di chiedere una scheda.
    pub(crate) fn needs_card(&mut self) -> bool {
        self.card.take_request(nova_rt::now())
    }

    /// Usa una scheda di questo gruppo, se ne manca una.
    pub(crate) fn use_cards(&mut self, group: Handle) {
        self.card.give(group);
        self.choose_card();
    }

    /// Passa a un'altra scheda, se serve. Le porte restano aperte, e anche le connessioni se il computer è
    /// riconoscibile come lo stesso.
    fn choose_card(&mut self) {
        if let Some(change) = self.card.choose() {
            self.stack.set_card(self.card.address());
            if change == Change::Identity {
                self.stack.forget_network(nova_rt::now());
            }
            // Il cavo della scheda nuova può portare a un'altra rete.
            self.cable = Some(Cable::default());
        }
    }

    /// Elabora ciò che è arrivato dalla rete e dai programmi.
    pub(crate) fn work(&mut self, manager: &mut Manager) -> Result<(), CallError> {
        self.card.check();
        self.card.find_wifi(manager)?;
        self.choose_card();
        let now = nova_rt::now();
        // Una scheda tolta equivale a un cavo scollegato.
        let cable = self.card.cable();
        let cable = cable.or(self.cable.map(|_| Cable::default()));
        if cable != self.cable && cable.is_some_and(|cable| cable.is_connected) {
            self.stack.restart(now);
        }
        self.cable = cable;
        self.tell_watchers();
        self.stack.poll(now, &mut self.card);
        let place = place(&self.guard, &self.stack);
        if self.guard.refresh(manager)? || place != self.place {
            self.apply_rules();
        }
        self.choose_names();
        self.names.work();
        self.answer_lookups();
        self.transfer(now);
        self.has_news = self.stack.poll(now, &mut self.card);
        self.card.notify();
        Ok(())
    }

    /// Interrompe ciò che le regole del firewall non permettono più.
    fn apply_rules(&mut self) {
        self.place = place(&self.guard, &self.stack);
        for connection in mem::take(&mut self.connections) {
            // Senza indirizzi la connessione è già finita.
            let blocked = self.stack.addresses(&connection.inner);
            let blocked = blocked.is_some_and(|[local, remote]| {
                let owner = &connection.owner;
                Filter::new(&self.guard, owner, Transport::Tcp, local.port()).blocks(
                    &self.stack,
                    connection.way,
                    remote,
                )
            });
            if blocked {
                self.stack.abort(connection.inner);
            } else {
                self.connections.push(connection);
            }
        }
        self.messages.iter_mut().for_each(Messages::forget);
    }

    /// Segue la scelta dell'amministratore. Le domande iniziate prima, in chiaro o a un altro server, si interrompono.
    fn choose_names(&mut self) {
        let server = self.guard.firewall().and_then(Firewall::names);
        if !self.names.choose(server) {
            return;
        }
        for lookup in mem::take(&mut self.lookups) {
            let failed = match lookup.search {
                Search::Plain(query) => {
                    self.stack.cancel(query);
                    Found::Addresses(None)
                }
                Search::Encrypted(question) => question.failed(),
            };
            tell_lookup(&lookup.channel, &failed);
        }
    }

    fn tell_watchers(&mut self) {
        let Some(Cable { is_connected, .. }) = self.cable else {
            return;
        };
        self.watchers.retain_mut(|watcher| {
            if watcher.sent == Some(is_connected) {
                return true;
            }
            let mut message = Message {
                protocol: PROTOCOL,
                kind: reply::CABLE,
                data: &[is_connected.into()],
                ..Message::default()
            };
            match watcher.channel.send(&mut message, Some(Duration::ZERO)) {
                Ok(()) => watcher.sent = Some(is_connected),
                // Non legge: riceverà lo stato di allora.
                Err(CallError::TimedOut) => {}
                Err(_) => return false,
            }
            true
        });
    }

    /// Sostituisce l'eventuale canale precedente dello stesso client.
    fn watch(&mut self, client: &Client) -> Result<Channel, Refusal> {
        let [near, far] = Channel::pair().map_err(|_| Refusal::Full)?;
        self.watchers
            .retain(|watcher| watcher.client != client.owner.number);
        self.watchers.push(Watcher {
            client: client.owner.number,
            channel: near,
            sent: None,
        });
        // Riceve subito lo stato attuale, se c'è una scheda.
        self.tell_watchers();
        Ok(far)
    }

    /// Trasferisce ciò che è pronto tra i programmi e i protocolli, e libera ciò che i programmi hanno
    /// lasciato.
    fn transfer(&mut self, now: Duration) {
        self.accept();
        self.tunnel.work(&mut self.stack);
        let mut index = 0;
        while index < self.connections.len() {
            let connection = &mut self.connections[index];
            if connection.work(now, &mut self.stack, &mut self.buffer) {
                index += 1;
            } else {
                self.connections.swap_remove(index).end(&mut self.stack);
            }
        }
        let mut index = 0;
        while index < self.messages.len() {
            if self.messages[index].work(now, &mut self.stack, &self.guard) {
                index += 1;
            } else {
                self.messages.swap_remove(index).end(&mut self.stack);
            }
        }
    }

    /// Prima di una nuova richiesta: ciò che il programma ha appena lasciato non deve contare nei limiti, né
    /// occupare una porta.
    fn release(&mut self, client: u64) {
        let now = nova_rt::now();
        self.transfer(now);
        // Le porte UDP lasciate attendono di inviare gli ultimi messaggi.
        if !self.messages.iter().any(Messages::is_closing) {
            return;
        }
        self.has_news |= self.stack.poll(now, &mut self.card);
        self.card.notify();
        self.transfer(now);
        let mut index = 0;
        while !self.has_room(client) && index < self.messages.len() {
            // Se la scheda non ha posto quei messaggi si perdono, come può succedere lungo la strada.
            if self.messages[index].is_closing() {
                self.messages.swap_remove(index).end(&mut self.stack);
            } else {
                index += 1;
            }
        }
    }

    /// Consegna gli esiti delle traduzioni concluse.
    fn answer_lookups(&mut self) {
        let now = nova_rt::now();
        for lookup in mem::take(&mut self.lookups) {
            let answer = match lookup.search {
                Search::Plain(query) => match self.stack.answer(query) {
                    Ok(answer) => Ok(Found::Addresses(answer.ok().and_then(Addresses::new))),
                    Err(query) => Err(Search::Plain(query)),
                },
                Search::Encrypted(question) => match self.names.answer(&question, now) {
                    Some(answer) => Ok(answer),
                    None => Err(Search::Encrypted(question)),
                },
            };
            match answer {
                Ok(answer) => tell_lookup(&lookup.channel, &answer),
                Err(search) => self.lookups.push(Lookup { search, ..lookup }),
            }
        }
        self.names.forget_answers();
    }

    /// Consegna le connessioni arrivate, finché il client ne può avere altre. Le altre attendono.
    fn accept(&mut self) {
        for mut listener in mem::take(&mut self.listeners) {
            // Il client non invia messaggi: conta solo la chiusura del canale.
            let state = listener.channel.receive(&mut [], Some(Duration::ZERO));
            if state.err() != Some(CallError::TimedOut) {
                self.stack.stop(listener.inner);
                continue;
            }
            let local = self.stack.listening_number(&listener.inner);
            while self.has_room(listener.owner.number)
                && let Some((inner, remote)) = self.stack.accept(&mut listener.inner)
            {
                let filter = Filter::new(&self.guard, &listener.owner, Transport::Tcp, local);
                if filter.blocks(&self.stack, Direction::Incoming, remote) {
                    self.stack.abort(inner);
                } else {
                    self.deliver(&listener, inner);
                }
            }
            self.listeners.push(listener);
        }
    }

    /// Senza risorse la connessione si interrompe, e l'altra parte lo viene a sapere.
    fn deliver(&mut self, listener: &Listener, inner: Inner) {
        let addresses = self.stack.addresses(&inner);
        let (Some(addresses), Ok((side, handles))) = (addresses, Connection::share(&self.wake))
        else {
            self.stack.abort(inner);
            return;
        };
        let addresses = addresses.map(encode_address);
        let mut message = Message {
            protocol: PROTOCOL,
            kind: reply::ACCEPTED,
            data: addresses.as_flattened(),
            handles,
        };
        let sent = listener.channel.send(&mut message, Some(Duration::ZERO));
        if sent.is_ok() {
            let connection =
                Connection::new(listener.owner.clone(), inner, Direction::Incoming, side);
            self.connections.push(connection);
        } else {
            self.stack.abort(inner);
        }
    }

    pub(crate) fn add_client(
        &mut self,
        access: Access,
        application: Option<Rc<Subject>>,
    ) -> Client {
        let number = self.next_client;
        self.next_client += 1;
        let owner = Owner {
            number,
            application,
        };
        Client {
            owner,
            access,
            is_vpn: false,
            is_translator: false,
        }
    }

    /// Vero se il client può avere un'altra connessione o porta UDP.
    fn has_room(&self, client: u64) -> bool {
        let connections = self.connections.iter().map(|connection| &connection.owner);
        let messages = self.messages.iter().map(|messages| &messages.owner);
        let all = connections.chain(messages);
        let own = all.clone().filter(|owner| owner.number == client);
        all.count() < MAX_CONNECTIONS && own.count() < MAX_PER_CLIENT
    }

    /// Chiude connessioni e porte del client, dopo aver inviato i dati rimasti, e ne annulla le traduzioni.
    pub(crate) fn remove_client(&mut self, client: &Client) {
        let connections = self.connections.iter_mut();
        for connection in
            connections.filter(|connection| connection.owner.number == client.owner.number)
        {
            connection.abandon();
        }
        let messages = self.messages.iter_mut();
        for messages in messages.filter(|messages| messages.owner.number == client.owner.number) {
            messages.abandon();
        }
        if client.is_vpn {
            self.tunnel.abandon();
        }
        self.watchers
            .retain(|watcher| watcher.client != client.owner.number);
        for lookup in mem::take(&mut self.lookups) {
            match lookup.search {
                _ if lookup.client != client.owner.number => self.lookups.push(lookup),
                Search::Plain(query) => self.stack.cancel(query),
                // La risposta arriverà, e nessuno la attende.
                Search::Encrypted(_) => {}
            }
        }
        for listener in mem::take(&mut self.listeners) {
            if listener.owner.number == client.owner.number {
                self.stack.stop(listener.inner);
            } else {
                self.listeners.push(listener);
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
        let question = Question::decode(request.kind, &buffer[..request.length]);
        if let Some(Question::Connect(_) | Question::Listen(_) | Question::Bind(_)) = question {
            self.release(client.owner.number);
        }
        let refusal = match question {
            Some(Question::Status) => {
                buffer[..Status::LENGTH].copy_from_slice(&self.status().encode());
                return Reply {
                    length: Status::LENGTH,
                    ..Reply::new(reply::STATUS)
                };
            }
            Some(Question::Watch) => match self.watch(client) {
                Ok(channel) => {
                    return Reply {
                        handles: [Some(channel.0), None, None, None],
                        ..Reply::new(reply::WATCHING)
                    };
                }
                Err(refusal) => refusal,
            },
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
            Some(Question::Resolve(name) | Question::FindKeys(name)) => match self.resolve(
                client,
                name,
                match question {
                    Some(Question::FindKeys(_)) => Wanted::Keys,
                    _ => Wanted::Addresses,
                },
            ) {
                Ok(channel) => {
                    return Reply {
                        handles: [Some(channel.0), None, None, None],
                        ..Reply::new(reply::RESOLVING)
                    };
                }
                Err(refusal) => refusal,
            },
            Some(Question::Listen(local)) => match self.listen(client, local) {
                Ok((channel, port)) => {
                    buffer[..2].copy_from_slice(&port.to_le_bytes());
                    return Reply {
                        length: 2,
                        handles: [Some(channel.0), None, None, None],
                        ..Reply::new(reply::LISTENING)
                    };
                }
                Err(refusal) => refusal,
            },
            Some(Question::Bind(local)) => match self.bind(client, local) {
                Ok((handles, port)) => {
                    buffer[..2].copy_from_slice(&port.to_le_bytes());
                    return Reply {
                        length: 2,
                        handles,
                        ..Reply::new(reply::BOUND)
                    };
                }
                Err(refusal) => refusal,
            },
            Some(Question::Share(access)) => {
                let application = client.owner.application.clone();
                return Reply {
                    share: Some(self.add_client(access.and(client.access), application)),
                    ..Reply::new(reply::SHARED)
                };
            }
            Some(Question::ShareApplication(access, application)) => {
                let own = client.owner.application.clone();
                let subject = || {
                    let profile = Profile::from_byte(application.profile)?;
                    Some(Rc::new(Subject {
                        profile,
                        name: application.name.into(),
                    }))
                };
                if let Some(application) = own.or_else(subject) {
                    let new = self.add_client(access.and(client.access), Some(application));
                    return Reply {
                        share: Some(new),
                        ..Reply::new(reply::SHARED)
                    };
                }
                Refusal::Request
            }
            Some(
                Question::TunnelList(_)
                | Question::TunnelStart(_)
                | Question::TunnelStop
                | Question::TunnelStatus,
            ) if !client.is_vpn => Refusal::Denied,
            Some(Question::TunnelList(list)) => match self.tunnel.add(list) {
                Ok(()) => return Reply::new(reply::DONE),
                Err(refusal) => refusal,
            },
            Some(Question::TunnelStart(start)) => {
                match self.tunnel.start(start, &mut self.stack, &self.wake) {
                    Ok(handles) => {
                        self.messages.iter_mut().for_each(Messages::forget);
                        return Reply {
                            handles,
                            ..Reply::new(reply::TUNNEL)
                        };
                    }
                    Err(refusal) => refusal,
                }
            }
            Some(Question::TunnelStop) => match self.tunnel.stop(&mut self.stack) {
                Ok(()) => {
                    self.messages.iter_mut().for_each(Messages::forget);
                    return Reply::new(reply::DONE);
                }
                Err(refusal) => refusal,
            },
            Some(Question::TunnelStatus) => {
                buffer[0] = self.tunnel.is_active.into();
                return Reply {
                    length: 1,
                    ..Reply::new(reply::TUNNEL_STATUS)
                };
            }
            Some(Question::Names) if !client.is_translator => Refusal::Denied,
            Some(Question::Names) => {
                let lookups = self.lookups.iter();
                let pending = lookups.filter_map(|lookup| match &lookup.search {
                    Search::Encrypted(question) => Some(question.repeat()),
                    Search::Plain(_) => None,
                });
                match self.names.join(pending) {
                    Ok(channel) => {
                        return Reply {
                            handles: [Some(channel.0), None, None, None],
                            ..Reply::new(reply::NAMES)
                        };
                    }
                    Err(_) => Refusal::Full,
                }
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
        let mut addresses = self.stack.addresses_v6();
        Status {
            is_connected: self.cable.is_some_and(|cable| cable.is_connected),
            address: configuration.map(|new| (new.address, new.prefix)),
            router: configuration.and_then(|new| new.router),
            name_servers: configuration.map_or([None; 3], |new| new.name_servers),
            addresses_v6: [addresses.next(), addresses.next()],
            router_card: self.stack.router_address().map(|address| address.0),
            names: self.names.state(),
        }
    }

    /// Restituisce il canale su cui il programma riceverà l'esito.
    fn resolve(&mut self, client: &Client, name: &str, wanted: Wanted) -> Result<Channel, Refusal> {
        let lookups = self.lookups.iter();
        let own = lookups.filter(|lookup| lookup.client == client.owner.number);
        if self.lookups.len() >= MAX_LOOKUPS || own.count() >= MAX_LOOKUPS_PER_CLIENT {
            return Err(Refusal::Full);
        }
        let [channel, far] = Channel::pair().map_err(|_| Refusal::Full)?;
        // Finché non si conosce la scelta dell'amministratore, un nome in chiaro potrebbe tradirla.
        if self.guard.is_unknown() {
            return Err(Refusal::NotFound);
        }
        self.choose_names();
        let search = if self.names.is_encrypted() {
            Search::Encrypted(self.names.ask(name, wanted).ok_or(Refusal::Name)?)
        } else if wanted == Wanted::Keys {
            // Il nome è già passato in chiaro: nasconderlo dopo non serve, e la domanda in più lo ripeterebbe.
            tell_lookup(&channel, &Found::Keys(Some(Keys::NONE)));
            return Ok(far);
        } else {
            let query = self.stack.resolve(name);
            Search::Plain(query.map_err(|refusal| match refusal {
                StackRefusal::NoAddress => Refusal::NoAddress,
                StackRefusal::Full => Refusal::Full,
                _ => Refusal::Name,
            })?)
        };
        self.lookups.push(Lookup {
            client: client.owner.number,
            search,
            channel,
        });
        Ok(far)
    }

    /// Restituisce il canale da cui il programma riceverà le connessioni e la porta.
    fn listen(&mut self, client: &Client, local: SocketAddr) -> Result<(Channel, u16), Refusal> {
        if !client.access.can_listen && !local.ip().is_loopback() {
            return Err(Refusal::Denied);
        }
        let listeners = self.listeners.iter();
        let own = listeners.filter(|listener| listener.owner.number == client.owner.number);
        if self.listeners.len() >= MAX_LISTENERS || own.count() >= MAX_LISTENERS_PER_CLIENT {
            return Err(Refusal::Full);
        }
        let [channel, far] = Channel::pair().map_err(|_| Refusal::Full)?;
        let inner = self.stack.listen(local).map_err(|refusal| match refusal {
            StackRefusal::InUse => Refusal::InUse,
            StackRefusal::Full => Refusal::Full,
            _ => Refusal::Address,
        })?;
        let port = self.stack.listening_number(&inner);
        self.listeners.push(Listener {
            owner: client.owner.clone(),
            inner,
            channel,
        });
        Ok((far, port))
    }

    /// Restituisce ciò che si consegna al programma e la porta.
    fn bind(&mut self, client: &Client, local: SocketAddr) -> Result<(Resources, u16), Refusal> {
        let can_listen = client.access.can_listen || local.ip().is_loopback();
        if local.port() != 0 && !can_listen {
            return Err(Refusal::Denied);
        }
        if !self.has_room(client.owner.number) {
            return Err(Refusal::Full);
        }
        let (side, handles) = Connection::share(&self.wake).map_err(|_| Refusal::Full)?;
        let inner = self.stack.bind(local).map_err(|refusal| match refusal {
            StackRefusal::InUse => Refusal::InUse,
            StackRefusal::Full => Refusal::Full,
            _ => Refusal::Address,
        })?;
        let port = self.stack.number(&inner);
        let messages = Messages::new(client, inner, side, can_listen, &self.stack);
        self.messages.push(messages);
        Ok((handles, port))
    }

    /// Restituisce ciò che si consegna al programma e l'indirizzo locale.
    fn connect(
        &mut self,
        client: &Client,
        remote: SocketAddr,
    ) -> Result<(Resources, SocketAddr), Refusal> {
        if !client.access.has_local && self.stack.is_local(remote.ip()) {
            return Err(Refusal::Denied);
        }
        let filter = Filter::new(&self.guard, &client.owner, Transport::Tcp, 0);
        if filter.blocks(&self.stack, Direction::Outgoing, remote) {
            return Err(Refusal::Denied);
        }
        if !self.has_room(client.owner.number) {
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
                let connection =
                    Connection::new(client.owner.clone(), inner, Direction::Outgoing, shared);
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

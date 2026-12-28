//! Richieste dei programmi e ricerca del server.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_identity_client::{
    Error as IdentityError, Identity, Refusal as IdentityRefusal, Reply as IdentityReply,
    Request as IdentityRequest, Ticket,
};
use nova_net_client::{Error as NetworkError, Lookup, Network, Refusal};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_secrets_client::Secrets;
use nova_service::{Audit, MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
use nova_vpn_protocol::{
    Failure, MAX_CONFIGURATION, MAX_LENGTH, PROTOCOL, Phase, Reply as Answer, Request as Question,
    State, Summary, TICKET, is_valid_name,
};
use nova_wireguard::{Configuration, Host};
use zeroize::Zeroizing;

use crate::link::Link;
use crate::store::{Store, compact};

/// Tempo concesso ai servizi dei nomi.
const SEARCH: Duration = Duration::from_secs(35);
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
/// Nome del servizio di identità.
const IDENTITY: &str = "identita";
const UNKNOWN: &str = "sconosciuto";
/// L'ora delle richieste si conserva in anticipo di tanto, così vale anche dopo un'interruzione.
const TIME_RESERVE: Duration = Duration::from_secs(600);
const TIME_MARGIN: Duration = Duration::from_secs(60);

pub struct Vpn {
    network: Option<Network>,
    session: Option<Session>,
    activity: Activity,
    /// Il servizio di rete tiene fermo il traffico, per una VPN iniziata prima che questo programma si interrompesse.
    is_blocked: bool,
    /// Perché l'ultimo collegamento non è iniziato, e quale era.
    failure: Option<(u32, Failure)>,
    audit: Audit,
}

/// La sessione in corso. Una sola alla volta usa il computer.
struct Session {
    user: String,
    store: Store,
}

/// Che cosa può fare chi possiede un canale.
pub enum Client {
    /// Avvia il sistema.
    System,
    Session(Option<Pending>),
}

/// Configurazione già letta, che attende la conferma di un amministratore. Appartiene a un solo canale: nessun altro
/// programma può sostituirla tra il riassunto mostrato e la conferma.
pub struct Pending(Zeroizing<Vec<u8>>);

enum Activity {
    Idle,
    /// Traduzione del nome del server, e quando rinunciare.
    Searching(Target, Lookup, Duration),
    Running(Target, Box<Link>),
}

/// La VPN scelta. Le chiavi si azzerano quando si conclude il collegamento.
struct Target {
    id: u32,
    configuration: Configuration,
    /// Fino a quando l'ora delle richieste è già conservata.
    reserved: Duration,
    /// Il registro delle operazioni contiene già il collegamento riuscito.
    is_recorded: bool,
}

impl Service for Vpn {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = false;
    type Client = Client;
    type Error = CallError;

    fn start(manager: &mut Manager, _: Resources) -> Result<Self, CallError> {
        let network = connect(manager)?;
        let is_blocked = network.as_ref().is_some_and(is_blocked);
        Ok(Self {
            network,
            session: None,
            activity: Activity::Idle,
            is_blocked,
            failure: None,
            audit: Audit::default(),
        })
    }

    fn connect(&mut self, name: &str) -> Option<Client> {
        name.is_empty().then_some(Client::System)
    }

    fn handle(
        &mut self,
        manager: &mut Manager,
        client: &mut Client,
        mut request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Client>, CallError> {
        let handle = request.handles[0].take();
        let mut data = [0; MAX_LENGTH];
        let question = Question::decode(request.kind, &buffer[..request.length]);
        let mut name = String::new();
        let result = match (client, question) {
            (_, None) => Err(Failure::Request),
            (Client::System, Some(Question::OpenSession(user))) => match handle {
                Some(secrets) => {
                    self.session = Some(Session {
                        user: user.into(),
                        store: Store(Secrets(Channel(secrets))),
                    });
                    Ok(Answer::Shared)
                }
                None => Err(Failure::Request),
            },
            (Client::System, Some(Question::CloseSession)) => {
                let result = self.end(manager)?;
                self.session = None;
                result.map(|()| Answer::Done)
            }
            (_, Some(Question::Share)) if self.session.is_some() => Ok(Answer::Shared),
            (Client::Session(pending), Some(question)) => {
                self.answer(manager, pending, question, handle, &mut name)?
            }
            _ => Err(Failure::Denied),
        };
        let answer = result.unwrap_or_else(Answer::Refused);
        // I nomi conservati rispettano il limite.
        let (kind, length) = answer.encode(&mut data).unwrap_or_default();
        buffer[..length].copy_from_slice(&data[..length]);
        Ok(Reply {
            length,
            share: matches!(answer, Answer::Shared).then_some(Client::Session(None)),
            ..Reply::new(kind)
        })
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        let lookup = match &self.activity {
            Activity::Searching(_, lookup, _) => Some(&lookup.channel().0),
            _ => None,
        };
        let link = match &self.activity {
            Activity::Running(_, link) => Some(link.channels()),
            _ => None,
        };
        lookup.into_iter().chain(link.into_iter().flatten())
    }

    fn timeout(&mut self) -> Option<Duration> {
        let now = nova_rt::now();
        match &self.activity {
            Activity::Idle => None,
            Activity::Searching(_, _, end) => Some(end.saturating_sub(now)),
            Activity::Running(_, link) => Some(link.timeout(now)),
        }
    }

    fn update(&mut self, manager: &mut Manager) -> Result<(), CallError> {
        let now = nova_rt::now();
        if let Activity::Searching(_, lookup, end) = &self.activity {
            let result = match lookup.wait(Some(Duration::ZERO)) {
                Err(NetworkError::TimedOut) if now < *end => return Ok(()),
                result => result,
            };
            self.finish_search(result.map(|addresses| addresses.as_slice().first().copied()));
        }
        let Activity::Running(target, link) = &mut self.activity else {
            return Ok(());
        };
        if !link.work(now) {
            self.network = None;
        }
        if link.needs_network(now) {
            if self.network.is_none() {
                self.network = connect(manager)?;
            }
            link.restore(self.network.as_ref(), &target.configuration);
        }
        if let Some(session) = &self.session {
            if link.time() + TIME_MARGIN > target.reserved {
                target.reserved = link.time() + TIME_RESERVE;
                session.store.set_time(target.reserved);
            }
            if link.is_known() && !target.is_recorded {
                target.is_recorded = true;
                self.audit
                    .record(manager, "vpn-collegata", &session.user, Outcome::Success);
            }
        }
        Ok(())
    }
}

/// Un errore delle chiamate interrompe il servizio, un rifiuto no.
type Answered<T> = Result<Result<T, Failure>, CallError>;

impl Vpn {
    fn answer<'a>(
        &mut self,
        manager: &mut Manager,
        pending: &mut Option<Pending>,
        question: Question<'_>,
        memory: Option<Handle>,
        name: &'a mut String,
    ) -> Answered<Answer<'a>> {
        // Lo stato e la rete non dipendono dai segreti.
        match question {
            Question::Prepare(length) => {
                // Chi sbaglia file non deve confermare quello di prima.
                *pending = None;
                return Ok(prepare(pending, memory, length));
            }
            Question::Disconnect => return Ok(self.end(manager)?.map(|()| Answer::Done)),
            Question::State => return Ok(Ok(Answer::State(self.state()))),
            Question::Connect(id) => return Ok(self.begin(manager, id)?.map(|()| Answer::Done)),
            _ => {}
        }
        let Some(session) = &self.session else {
            return Ok(Err(Failure::Locked));
        };
        Ok(match question {
            Question::Add {
                ticket,
                name: wanted,
            } => {
                let result = add(manager, session, &mut self.audit, pending, ticket, wanted);
                result.map(|id| Answer::Entry(id, ""))
            }
            Question::Describe(id) => describe(&session.store, memory, id),
            Question::GetEntry(index) => session.store.entry(index).map(|(id, stored)| {
                *name = stored.name;
                Answer::Entry(id, name)
            }),
            Question::Remove(id) if self.active() == Some(id) => Err(Failure::Request),
            Question::Remove(id) => {
                let result = session.store.remove(id);
                if result != Err(Failure::NotFound) {
                    let outcome = outcome(result);
                    self.audit
                        .record(manager, "vpn-rimossa", &session.user, outcome);
                }
                result.map(|()| Answer::Done)
            }
            _ => Err(Failure::Denied),
        })
    }

    fn active(&self) -> Option<u32> {
        match &self.activity {
            Activity::Idle => None,
            Activity::Searching(target, ..) | Activity::Running(target, _) => Some(target.id),
        }
    }

    /// Inizia il collegamento, o ripete lo scambio delle chiavi se è già in corso.
    fn begin(&mut self, manager: &mut Manager, id: u32) -> Answered<()> {
        match &mut self.activity {
            Activity::Idle => {}
            Activity::Searching(target, ..) | Activity::Running(target, _) if target.id != id => {
                return Ok(Err(Failure::Request));
            }
            Activity::Searching(..) => return Ok(Ok(())),
            Activity::Running(_, link) => {
                link.greet();
                return Ok(Ok(()));
            }
        }
        self.failure = None;
        let Some(Session { store, .. }) = &self.session else {
            return Ok(Err(Failure::Locked));
        };
        let stored = store.load(id);
        let configuration = match stored.and_then(|stored| configuration(&stored.text)) {
            Ok(configuration) => configuration,
            Err(failure) => return Ok(Err(failure)),
        };
        // Il canale di prima può essere chiuso, se il servizio di rete è ripartito.
        if self
            .network
            .as_ref()
            .is_none_or(|network| network.status().is_err())
        {
            self.network = connect(manager)?;
        }
        let Some(network) = &self.network else {
            return Ok(Err(Failure::Unavailable));
        };
        let lookup = match &configuration.peer.endpoint.host {
            Host::Address(address) => Err(*address),
            // Con il traffico fermo non si può chiedere un nome a nessuno.
            Host::Name(_) if self.is_blocked => match store.last_address(id) {
                Some(address) => Err(address),
                None => return Ok(Err(Failure::NoNetwork)),
            },
            Host::Name(name) => match network.resolve(name) {
                Ok(lookup) => Ok(lookup),
                Err(error) => {
                    return Ok(Err(match error {
                        NetworkError::Refused(Refusal::NoAddress) => Failure::NoNetwork,
                        NetworkError::Refused(Refusal::Name) => Failure::ServerName,
                        _ => Failure::Unavailable,
                    }));
                }
            },
        };
        let target = Target {
            id,
            configuration,
            reserved: Duration::ZERO,
            is_recorded: false,
        };
        Ok(match lookup {
            Ok(lookup) => {
                self.activity = Activity::Searching(target, lookup, nova_rt::now() + SEARCH);
                Ok(())
            }
            Err(address) => self.start_link(target, address),
        })
    }

    fn finish_search(&mut self, result: Result<Option<IpAddr>, NetworkError>) {
        let activity = std::mem::replace(&mut self.activity, Activity::Idle);
        let Activity::Searching(target, ..) = activity else {
            return;
        };
        let id = target.id;
        let result = match result {
            Ok(Some(address)) => self.start_link(target, address),
            Err(NetworkError::Unavailable) => {
                self.network = None;
                Err(Failure::Unavailable)
            }
            _ => Err(Failure::ServerName),
        };
        self.failure = result.err().map(|failure| (id, failure));
    }

    fn start_link(&mut self, mut target: Target, address: IpAddr) -> Result<(), Failure> {
        let network = self.network.as_ref().ok_or(Failure::Unavailable)?;
        let store = &self.session.as_ref().ok_or(Failure::Locked)?.store;
        let server = SocketAddr::new(address, target.configuration.peer.endpoint.port);
        let link = Link::start(network, &target.configuration, server, store.time())?;
        target.reserved = link.time() + TIME_RESERVE;
        store.set_time(target.reserved);
        store.set_last_address(target.id, address);
        self.activity = Activity::Running(target, Box::new(link));
        self.is_blocked = false;
        Ok(())
    }

    /// Conclude il collegamento. Le chiavi si azzerano comunque, anche se la rete non si può riaprire.
    fn end(&mut self, manager: &mut Manager) -> Answered<()> {
        let activity = std::mem::replace(&mut self.activity, Activity::Idle);
        if let (Activity::Running(target, link), Some(session)) = (&activity, &self.session) {
            session.store.set_time(link.time());
            let (action, outcome) = match target.is_recorded || link.is_known() {
                true => ("vpn-scollegata", Outcome::Success),
                false => ("vpn-collegata", Outcome::Failure),
            };
            self.audit.record(manager, action, &session.user, outcome);
        }
        self.is_blocked |= matches!(activity, Activity::Running(..));
        drop(activity);
        self.failure = None;
        let stop = |network: &Option<Network>| {
            let network = network.as_ref();
            network.is_some_and(|network| network.stop_tunnel().is_ok())
        };
        if !stop(&self.network) {
            self.network = connect(manager)?;
            if !stop(&self.network) {
                return Ok(Err(Failure::Unavailable));
            }
        }
        self.is_blocked = false;
        Ok(Ok(()))
    }

    fn state(&self) -> State {
        let (phase, is_exclusive) = match &self.activity {
            Activity::Running(target, link) => {
                return State {
                    active: Some(target.id),
                    ..link.state(nova_rt::now())
                };
            }
            Activity::Searching(target, ..) => {
                (Phase::Searching, target.configuration.carries_everything())
            }
            Activity::Idle if self.is_blocked => (Phase::Blocked, false),
            Activity::Idle => (Phase::Idle, false),
        };
        State {
            phase,
            active: self.active().or(self.failure.map(|(id, _)| id)),
            failure: self.failure.map(|(_, failure)| failure),
            is_exclusive,
            ..State::default()
        }
    }
}

fn outcome(result: Result<(), Failure>) -> Outcome {
    match result {
        Ok(()) => Outcome::Success,
        Err(_) => Outcome::Failure,
    }
}

fn map(memory: Option<Handle>) -> Result<Mapping, Failure> {
    let mapping = memory.and_then(|memory| SharedMemory(memory).map(true).ok());
    let mapping = mapping.filter(|mapping| mapping.length() == MAX_CONFIGURATION);
    mapping.ok_or(Failure::Request)
}

/// Legge una configurazione e scrive il riassunto al suo posto.
fn prepare<'a>(
    pending: &mut Option<Pending>,
    memory: Option<Handle>,
    length: u32,
) -> Result<Answer<'a>, Failure> {
    const EMPTY: [u8; 4096] = [0; 4096];
    let mapping = map(memory)?;
    let mut text = Zeroizing::new(vec![0; length as usize]);
    mapping.read(0, &mut text);
    for start in (0..MAX_CONFIGURATION).step_by(EMPTY.len()) {
        mapping.write(start, &EMPTY);
    }
    let configuration = match Configuration::parse(&text) {
        Ok(configuration) => configuration,
        Err(error) => return Ok(Answer::Invalid(error.line.unwrap_or(0) as u32)),
    };
    let answer = write_summary(&mapping, &configuration)?;
    *pending = Some(Pending(compact(&text)));
    Ok(answer)
}

/// Le configurazioni conservate sono già state controllate, da questa versione o da una precedente.
fn configuration(text: &[u8]) -> Result<Configuration, Failure> {
    Configuration::parse(text).map_err(|_| Failure::Configuration)
}

fn describe<'a>(store: &Store, memory: Option<Handle>, id: u32) -> Result<Answer<'a>, Failure> {
    let mapping = map(memory)?;
    let configuration = configuration(&store.load(id)?.text)?;
    write_summary(&mapping, &configuration)
}

fn write_summary<'a>(
    mapping: &Mapping,
    configuration: &Configuration,
) -> Result<Answer<'a>, Failure> {
    let peer = &configuration.peer;
    let mut ignored: Vec<_> = configuration.ignored.iter().collect();
    ignored.sort_unstable_by_key(|ignored| ignored.setting);
    ignored.dedup_by_key(|ignored| ignored.setting);
    let networks =
        |list: &[nova_wireguard::Network]| list.iter().map(ToString::to_string).collect();
    let summary = Summary {
        server: peer.endpoint.to_string(),
        addresses: networks(&configuration.addresses),
        networks: networks(peer.allowed.as_slice()),
        name_servers: configuration.dns.iter().map(ToString::to_string).collect(),
        is_exclusive: configuration.carries_everything(),
        keepalive: peer.keepalive,
        ignored: ignored
            .iter()
            .map(|ignored| ignored.setting.into())
            .collect(),
    };
    let text = summary.write();
    if text.len() > MAX_CONFIGURATION {
        return Err(Failure::Configuration);
    }
    mapping.write(0, text.as_bytes());
    Ok(Answer::Described(text.len() as u32))
}

/// Conserva la configurazione in attesa, se un amministratore è d'accordo.
fn add(
    manager: &mut Manager,
    session: &Session,
    audit: &mut Audit,
    pending: &mut Option<Pending>,
    ticket: [u8; TICKET],
    name: &str,
) -> Result<u32, Failure> {
    let Some(Pending(text)) = pending else {
        return Err(Failure::Request);
    };
    if !is_valid_name(name) {
        return Err(Failure::Name);
    }
    let administrator = match redeem(manager, Ticket(ticket)) {
        Ok(administrator) => administrator,
        Err(failure) => {
            if failure == Failure::Denied {
                audit.record(manager, "amministrazione", UNKNOWN, Outcome::Denied);
            }
            return Err(failure);
        }
    };
    let result = session.store.add(name, text);
    let outcome = outcome(result.map(drop));
    audit.record(manager, "vpn-aggiunta", &administrator, outcome);
    if result.is_ok() {
        *pending = None;
    }
    result
}

/// Nome dell'amministratore a cui il servizio di identità ha dato il biglietto.
fn redeem(manager: &mut Manager, ticket: Ticket) -> Result<String, Failure> {
    let identity = manager.connect(IDENTITY).ok().flatten().map(Identity);
    let identity = identity.ok_or(Failure::Unavailable)?;
    match identity.ask(&IdentityRequest::RedeemVpn(ticket), TIMEOUT) {
        Ok((IdentityReply::User(user), _)) => Ok(user.name),
        Err(IdentityError::Refused(
            IdentityRefusal::Wrong | IdentityRefusal::Denied | IdentityRefusal::NotFound,
        )) => Err(Failure::Denied),
        _ => Err(Failure::Unavailable),
    }
}

fn connect(manager: &mut Manager) -> Result<Option<Network>, CallError> {
    let channel = manager.connect(nova_net_client::SERVICE)?;
    Ok(channel.map(|Channel(handle)| Network(Channel(handle))))
}

/// Nel dubbio il traffico si considera fermo: chi si scollega lo riapre.
fn is_blocked(network: &Network) -> bool {
    network.has_tunnel().unwrap_or(true)
}

//! Il servizio: riceve dal servizio di rete il server scelto e le domande, e le affida a un altro thread per rispondere
//! intanto al gestore.

use std::cell::Cell;
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::mem::ManuallyDrop;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use nova_net_client::names::{Answer, Order, State, Wanted, send_answer};
use nova_net_client::{Addresses, Error as NetworkError, Keys, Network, Stream};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
use nova_tls::revocation::Certificate;
use nova_tls::{Client, is_public};

use crate::{Connection, Error, Kind, PORT};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
/// Dopo un'interruzione del servizio di rete.
const RECONNECT: Duration = Duration::from_secs(2);
/// Tempo per collegarsi al server e riconoscerlo.
const OPENING: Duration = Duration::from_secs(8);
/// Tempo per una risposta.
const ANSWER: Duration = Duration::from_secs(5);
/// Tempo per avere l'elenco dei certificati revocati, e la sua lunghezza massima: leggerlo occupa sette volte tanto.
const LIST: Duration = Duration::from_secs(4);
const MAX_LIST: usize = 512 << 10;
/// Quanto vale ciò che si sa di un certificato, se l'elenco è arrivato e se no.
const LIFETIME: Duration = Duration::from_hours(1);
const LIFETIME_WITHOUT: Duration = Duration::from_mins(5);
const AUTHORITIES: &str = "/autorita";

pub struct Translator {
    client: Client,
    /// Il servizio di rete, e chi lavora per lui. Chiudendo il canale delle richieste il thread finisce.
    link: Option<(Arc<Channel>, Sender<Task>)>,
}

/// Il server scelto e il nome del suo certificato.
type Server = (IpAddr, String);

/// Lavoro per l'altro thread.
enum Task {
    /// Il server scelto è un altro, o nessuno.
    Use(Option<Server>),
    Ask(u16, String, Wanted),
}

#[derive(Debug)]
pub enum Problem {
    Call(CallError),
    Authorities(io::Error),
}

impl From<CallError> for Problem {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

/// Autorità riconosciute da tutti, più quelle nella cartella.
fn client(folder: Option<Handle>) -> io::Result<Client> {
    let Some(folder) = folder else {
        return Client::public();
    };
    std::os::nova::attach_folder(AUTHORITIES, ManuallyDrop::new(folder).raw())?;
    let mut others = Vec::new();
    for entry in fs::read_dir(AUTHORITIES)? {
        others.push(fs::read(entry?.path())?);
    }
    let others: Vec<&[u8]> = others.iter().map(Vec::as_slice).collect();
    Client::public_and(&others)
}

impl Service for Translator {
    /// Nessuno può chiedere nulla a questo servizio: è lui a collegarsi a quello di rete.
    const PROTOCOL: u32 = 0;
    const HAS_RESOURCES: bool = true;
    type Client = ();
    type Error = Problem;

    fn start(_: &mut Manager, [folder, ..]: Resources) -> Result<Self, Problem> {
        Ok(Self {
            client: client(folder).map_err(Problem::Authorities)?,
            link: None,
        })
    }

    fn connect(&mut self, _: &str) -> Option<()> {
        None
    }

    fn handle(
        &mut self,
        _: &mut Manager,
        (): &mut (),
        _: Request,
        _: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<()>, Problem> {
        Ok(Reply::new(0))
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        self.link.iter().map(|(channel, _)| &channel.0)
    }

    fn timeout(&mut self) -> Option<Duration> {
        self.link.is_none().then_some(RECONNECT)
    }

    fn update(&mut self, manager: &mut Manager) -> Result<(), Problem> {
        if self.link.is_none() {
            let network = manager.connect(nova_net_client::SERVICE)?.map(Network);
            self.link = network.and_then(|network| self.join(network));
        }
        if let Some((channel, tasks)) = &self.link
            && forward(channel, tasks).is_err()
        {
            self.link = None;
        }
        Ok(())
    }
}

/// Consegna all'altro thread ciò che è arrivato.
fn forward(channel: &Channel, tasks: &Sender<Task>) -> Result<(), CallError> {
    let mut buffer = [0; nova_net_client::MAX_LENGTH];
    loop {
        let received = match channel.receive(&mut buffer, Some(Duration::ZERO)) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return Ok(()),
            Err(error) => return Err(error),
        };
        let order = Order::decode(received.kind, &buffer[..received.length]);
        let task = match order.ok_or(CallError::Argument)? {
            Order::Use(server) => Task::Use(server.map(|(address, name)| (address, name.into()))),
            Order::Ask(id, name, wanted) => Task::Ask(id, name.into(), wanted),
        };
        tasks.send(task).map_err(|_| CallError::Closed)?;
    }
}

impl Translator {
    fn join(&self, network: Network) -> Option<(Arc<Channel>, Sender<Task>)> {
        let channel = Arc::new(network.serve_names().ok()?);
        let (sender, tasks) = mpsc::channel();
        let worker = Worker {
            client: self.client.clone(),
            network,
            channel: Arc::clone(&channel),
            server: None,
            connection: None,
            checked: None,
            next: 0,
        };
        thread::spawn(move || worker.run(&tasks));
        Some((channel, sender))
    }
}

struct Worker {
    client: Client,
    network: Network,
    /// Verso il servizio di rete.
    channel: Arc<Channel>,
    server: Option<Server>,
    connection: Option<Connection<Limited>>,
    /// Certificato che non risulta revocato, e fino a quando non serve chiederlo di nuovo.
    checked: Option<(Certificate, Duration)>,
    /// Numero della prossima domanda. In una connessione cifrata non serve che sia imprevedibile.
    next: u16,
}

impl Worker {
    fn run(mut self, tasks: &Receiver<Task>) {
        while let Ok(task) = tasks.recv() {
            let is_told = match task {
                Task::Use(server) => {
                    self.connection = None;
                    self.server = server;
                    // Ci si collega subito: chi ha scelto il server vuole sapere se funziona.
                    self.server.is_none() || {
                        let result = self.open();
                        self.tell(&Answer::State(state(result)))
                    }
                }
                Task::Ask(id, name, Wanted::Addresses) => {
                    let result = self.retry(|worker| worker.translate(&name));
                    let addresses = result.iter().flatten().copied();
                    let is_told = self.tell(&Answer::Addresses(id, Addresses::new(addresses)));
                    is_told && self.tell(&Answer::State(state(result.map(drop))))
                }
                Task::Ask(id, name, Wanted::Keys) => {
                    let result = self.retry(|worker| worker.find_keys(&name));
                    // Troppo lunghe per un messaggio: sono di un tipo che non si sa ancora usare.
                    let keys = result.as_ref().ok();
                    let keys = keys.map(|keys| Keys::new(keys).unwrap_or(Keys::NONE));
                    let is_told = self.tell(&Answer::Keys(id, keys));
                    is_told && self.tell(&Answer::State(state(result.map(drop))))
                }
            };
            if !is_told {
                return;
            }
        }
    }

    fn tell(&self, answer: &Answer) -> bool {
        send_answer(&self.channel, answer, TIMEOUT).is_ok()
    }

    fn open(&mut self) -> Result<(), Error> {
        let (address, name) = self.server.as_ref().ok_or(Error::Network)?;
        let end = Cell::new(nova_rt::now() + OPENING);
        let remote = SocketAddr::new(*address, PORT);
        let stream = self.network.connect(remote, Some(OPENING));
        let stream = stream.map_err(|_| Error::Network)?;
        let connection = Connection::open(&self.client, name, Limited { stream, end })?;
        let certificate = connection.certificate();
        self.connection = Some(connection);
        match certificate {
            Some(certificate) => self.check(certificate),
            None => Ok(()),
        }
    }

    /// Un certificato revocato non dimostra più nulla. Se l'elenco non arriva ci si fida, come fa NOVA Browser.
    fn check(&mut self, certificate: Certificate) -> Result<(), Error> {
        let now = nova_rt::now();
        if let Some((known, end)) = &self.checked
            && *known == certificate
            && now < *end
        {
            return Ok(());
        }
        let is_revoked = self.is_revoked(&certificate);
        if is_revoked == Some(true) {
            self.connection = None;
            return Err(Error::Certificate);
        }
        let lifetime = if is_revoked.is_some() {
            LIFETIME
        } else {
            LIFETIME_WITHOUT
        };
        self.checked = Some((certificate, now + lifetime));
        // Chiedere dov'è l'elenco può averla interrotta.
        self.connection.as_ref().map(drop).ok_or(Error::Network)
    }

    /// `None` se l'autorità non lo dice, o se il suo elenco non arriva.
    fn is_revoked(&mut self, certificate: &Certificate) -> Option<bool> {
        let place = certificate.list()?;
        // Il servizio di rete chiederebbe il nome a noi: si usa la connessione appena aperta.
        let addresses = match place.host.parse() {
            Ok(address) => vec![address],
            Err(_) => self.translate(&place.host).ok()?,
        };
        let address = addresses.into_iter().find(|address| is_public(*address))?;
        let end = Cell::new(nova_rt::now() + LIST);
        let remote = SocketAddr::new(address, place.port);
        let stream = self.network.connect(remote, Some(LIST)).ok()?;
        let mut stream = Limited { stream, end };
        self.client
            .ask_list(certificate, &place, &mut stream, MAX_LIST)
    }

    /// Un server chiude le connessioni ferme: una vecchia che non funziona si riapre, una volta sola.
    fn retry<T>(&mut self, ask: impl Fn(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        let was_open = self.connection.is_some();
        match ask(self) {
            Err(Error::Network) if was_open => ask(self),
            result => result,
        }
    }

    /// Una domanda, su una connessione che si chiude se non va a buon fine.
    fn ask<T>(
        &mut self,
        question: impl FnOnce(&mut Connection<Limited>, u16) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if self.connection.is_none() {
            self.open()?;
        }
        self.next = self.next.wrapping_add(1);
        let connection = self.connection.as_mut().ok_or(Error::Network)?;
        connection.channel().end.set(nova_rt::now() + ANSWER);
        let result = question(connection, self.next);
        if matches!(result, Err(error) if error != Error::Name) {
            self.connection = None;
        }
        result
    }

    fn find_keys(&mut self, name: &str) -> Result<Vec<u8>, Error> {
        match self.ask(|connection, id| connection.ask_keys(id, name)) {
            Err(Error::Name) => Ok(Vec::new()),
            result => result,
        }
    }

    fn translate(&mut self, name: &str) -> Result<Vec<IpAddr>, Error> {
        let status = self.network.status().map_err(|_| Error::Network)?;
        let has_v6 = status.addresses_v6[0].is_some();
        let has_v4 = status.address.is_some();
        if !has_v4 && !has_v6 {
            return Err(Error::Network);
        }
        // Prima IPv4, se la rete lo usa.
        let kinds = [(Kind::V4, has_v4), (Kind::V6, has_v6)];
        let mut found = Vec::new();
        for (kind, _) in kinds.into_iter().filter(|(_, is_used)| *is_used) {
            match self.ask(|connection, id| connection.ask(id, name, kind)) {
                Ok(addresses) => found.extend(addresses),
                Err(Error::Name) => return Ok(Vec::new()),
                Err(error) => return Err(error),
            }
        }
        Ok(found)
    }
}

fn state(result: Result<(), Error>) -> State {
    match result {
        Ok(()) | Err(Error::Name) => State::Ready,
        Err(Error::Network) => State::Unreachable,
        Err(Error::Certificate) => State::Certificate,
        Err(Error::Date) => State::Date,
        Err(Error::Server) => State::Server,
    }
}

/// Una connessione che non attende oltre un certo istante.
struct Limited {
    stream: Stream,
    end: Cell<Duration>,
}

fn failed(error: NetworkError) -> io::Error {
    match error {
        NetworkError::TimedOut => ErrorKind::TimedOut,
        _ => ErrorKind::ConnectionAborted,
    }
    .into()
}

impl Limited {
    fn left(&self) -> Option<Duration> {
        Some(self.end.get().saturating_sub(nova_rt::now()))
    }
}

impl Read for Limited {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        let left = self.left();
        self.stream.receive(target, left).map_err(failed)
    }
}

impl Write for Limited {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let left = self.left();
        self.stream.send(data, left).map_err(failed)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

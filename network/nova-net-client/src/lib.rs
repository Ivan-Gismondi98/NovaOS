//! Accesso dei programmi al servizio di rete.

#![no_std]
#![forbid(unsafe_code)]

pub mod names;
pub mod tunnel;

use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use core::time::Duration;

use nova_net_protocol::message::{MAX_MESSAGE, MessageReceiver, MessageSender, Reach, max_message};
use nova_net_protocol::stream::{self, Broken, Direction, Memory, Receiver, Sender, State, Wish};
use nova_net_protocol::{ADDRESS_LENGTH, MAX_NAME, PROTOCOL, Request, decode_address, reply};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle, Message, Received};
use nova_rt::memory::{Mapping, SharedMemory};

pub use nova_net_protocol::names::Keys;
pub use nova_net_protocol::{Access, Addresses, Application, MAX_LENGTH, Refusal, SERVICE, Status};

/// Un servizio bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Memoria condivisa di una connessione, usata anche dal servizio.
pub struct Shared(pub Mapping);

impl Memory for Shared {
    fn load(&self, offset: usize) -> u32 {
        self.0.load(offset)
    }

    fn store(&self, offset: usize, value: u32) {
        self.0.store(offset, value);
    }

    fn read(&self, offset: usize, target: &mut [u8]) {
        self.0.read(offset, target);
    }

    fn write(&self, offset: usize, source: &[u8]) {
        self.0.write(offset, source);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Il servizio ha rifiutato la richiesta.
    Refused(Refusal),
    /// Il servizio non risponde, non rispetta il protocollo oppure non c'è più.
    Unavailable,
    /// L'altra parte ha rifiutato la connessione, l'ha interrotta o non risponde.
    Closed,
    TimedOut,
    /// Il messaggio non entra in un pacchetto.
    Length,
}

impl From<Broken> for Error {
    fn from(_: Broken) -> Self {
        Self::Unavailable
    }
}

/// Attende il prossimo cambiamento del cavo. Vero se è collegato. Un messaggio errato vale come un canale
/// chiuso.
pub fn read_cable(channel: &Channel, timeout: Option<Duration>) -> Result<bool, CallError> {
    let mut data = [0; 1];
    let received = channel.receive(&mut data, timeout)?;
    let expected = (PROTOCOL, reply::CABLE, 1);
    if (received.protocol, received.kind, received.length) != expected {
        return Err(CallError::Closed);
    }
    Ok(data == [1])
}

/// Servizio di rete.
#[derive(Debug)]
pub struct Network(pub Channel);

impl Network {
    pub fn status(&self) -> Result<Status, Error> {
        let mut answer = [0; MAX_LENGTH];
        let received = self.ask(Request::Status, &mut answer)?;
        Status::decode(&answer[..received.length])
            .filter(|_| received.kind == reply::STATUS)
            .ok_or(Error::Unavailable)
    }

    /// Chiede un canale da consegnare a un altro programma. Resta valido anche dopo la fine di questo.
    /// Di `access` vale solo ciò che può fare anche questo.
    pub fn share(&self, access: Access) -> Result<Self, Error> {
        self.request_share(access, TIMEOUT)
            .and_then(|()| self.receive_share(TIMEOUT))
            .unwrap_or(Err(Error::Unavailable))
    }

    /// Come [`Self::share`], per un'applicazione, a cui si applicano le regole del firewall che la riguardano.
    pub fn share_application(
        &self,
        access: Access,
        application: Application<'_>,
    ) -> Result<Self, Error> {
        self.send(Request::ShareApplication(access, application), TIMEOUT)
            .and_then(|()| self.receive_share(TIMEOUT))
            .unwrap_or(Err(Error::Unavailable))
    }

    /// Prima metà di [`Self::share`], per chi intanto deve attendere anche altro.
    pub fn request_share(
        &self,
        access: Access,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        self.send(Request::Share(access), timeout)
    }

    /// Seconda metà di [`Self::share`]. L'errore esterno riguarda il canale verso il servizio.
    pub fn receive_share(
        &self,
        timeout: Option<Duration>,
    ) -> Result<Result<Self, Error>, CallError> {
        let received = self.0.receive(&mut [0; MAX_LENGTH], timeout)?;
        Ok(match (received.protocol, received.kind, received.handles) {
            (PROTOCOL, reply::SHARED, [Some(channel), None, None, None]) => {
                Ok(Self(Channel(channel)))
            }
            (PROTOCOL, reply::SHARED, _) => Err(Error::Refused(Refusal::Full)),
            _ => Err(Error::Unavailable),
        })
    }

    /// Chiede un canale su cui sapere quando il cavo viene collegato o scollegato, da leggere con
    /// [`read_cable`].
    pub fn request_watch(&self, timeout: Option<Duration>) -> Result<(), CallError> {
        self.send(Request::Watch, timeout)
    }

    /// Risposta a [`Self::request_watch`]. L'errore esterno riguarda il canale verso il servizio.
    pub fn receive_watch(
        &self,
        timeout: Option<Duration>,
    ) -> Result<Result<Channel, Error>, CallError> {
        let received = self.0.receive(&mut [0; MAX_LENGTH], timeout)?;
        Ok(match (received.protocol, received.kind, received.handles) {
            (PROTOCOL, reply::WATCHING, [Some(channel), None, None, None]) => Ok(Channel(channel)),
            _ => Err(Error::Unavailable),
        })
    }

    /// Apre una connessione TCP e attende che sia pronta.
    pub fn connect(&self, remote: SocketAddr, timeout: Option<Duration>) -> Result<Stream, Error> {
        let (connection, channel) = self.begin(remote)?;
        let mut stream = Stream {
            connection,
            channel,
        };
        stream.wait_until(timeout, |connection| {
            Ok(connection.is_ready()?.then_some(()))
        })?;
        Ok(stream)
    }

    /// Inizia una connessione TCP. Il canale riceve un messaggio vuoto a ogni novità e si chiude quando il
    /// servizio la lascia.
    pub fn begin(&self, remote: SocketAddr) -> Result<(Connection, Channel), Error> {
        let mut answer = [0; MAX_LENGTH];
        let received = self.ask(Request::Connect(remote), &mut answer)?;
        let local = decode_address(&answer[..received.length]);
        match (received.kind, received.handles) {
            (reply::OPENED, handles) => open(handles, local),
            _ => Err(refusal(received.kind, &answer[..received.length])),
        }
    }

    /// Accetta connessioni TCP a una porta; con zero la sceglie il servizio. L'indirizzo dice soltanto da chi:
    /// `::` da tutti, gli altri da chi usa lo stesso tipo di indirizzi.
    pub fn listen(&self, local: SocketAddr) -> Result<Listener, Error> {
        let mut answer = [0; MAX_LENGTH];
        let received = self.ask(Request::Listen(local), &mut answer)?;
        let answer = &answer[..received.length];
        match (received.kind, received.handles, answer) {
            (reply::LISTENING, [Some(channel), None, None, None], &[low, high]) => Ok(Listener {
                channel: Channel(channel),
                port: u16::from_le_bytes([low, high]),
            }),
            _ => Err(refusal(received.kind, answer)),
        }
    }

    /// Apre una porta UDP, indicata come per [`Self::listen`]. Il canale riceve un messaggio vuoto a ogni
    /// novità e si chiude quando il servizio la lascia.
    pub fn bind(&self, local: SocketAddr) -> Result<(Port, Channel), Error> {
        let mut answer = [0; MAX_LENGTH];
        let received = self.ask(Request::Bind(local), &mut answer)?;
        let answer = &answer[..received.length];
        let (reply::BOUND, &[low, high]) = (received.kind, answer) else {
            return Err(refusal(received.kind, answer));
        };
        let (memory, other, channel) = map(received.handles)?;
        let port = Port {
            memory,
            outgoing: MessageSender::new(Direction::Outgoing),
            incoming: MessageReceiver::new(Direction::Incoming),
            other,
            number: u16::from_le_bytes([low, high]),
        };
        Ok((port, channel))
    }

    /// Inizia a tradurre un nome in indirizzi.
    pub fn resolve(&self, name: &str) -> Result<Lookup, Error> {
        self.look_up(name, Request::Resolve(name))
    }

    /// Inizia a cercare le chiavi con cui un sito fa nascondere il proprio nome: vedere [`Lookup::wait_keys`].
    pub fn find_keys(&self, name: &str) -> Result<Lookup, Error> {
        self.look_up(name, Request::FindKeys(name))
    }

    fn look_up(&self, name: &str, request: Request<'_>) -> Result<Lookup, Error> {
        if name.is_empty() || name.len() > MAX_NAME {
            return Err(Error::Refused(Refusal::Name));
        }
        let mut answer = [0; MAX_LENGTH];
        let received = self.ask(request, &mut answer)?;
        match (received.kind, received.handles) {
            (reply::RESOLVING, [Some(channel), None, None, None]) => Ok(Lookup(Channel(channel))),
            _ => Err(refusal(received.kind, &answer[..received.length])),
        }
    }

    fn send(&self, request: Request<'_>, timeout: Option<Duration>) -> Result<(), CallError> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        self.0.send(&mut message, timeout)
    }

    fn ask(&self, request: Request<'_>, answer: &mut [u8; MAX_LENGTH]) -> Result<Received, Error> {
        self.send(request, TIMEOUT)
            .and_then(|()| self.0.receive(answer, TIMEOUT))
            .ok()
            .filter(|received| received.protocol == PROTOCOL)
            .ok_or(Error::Unavailable)
    }
}

/// Prepara ciò che il servizio condivide per una connessione o una porta.
fn map(handles: [Option<Handle>; 4]) -> Result<(Shared, Event, Channel), Error> {
    let [Some(memory), Some(other), Some(channel), None] = handles else {
        return Err(Error::Unavailable);
    };
    let memory = SharedMemory(memory)
        .map(true)
        .ok()
        .filter(|memory| memory.length() == stream::LENGTH)
        .ok_or(Error::Unavailable)?;
    Ok((Shared(memory), Event(other), Channel(channel)))
}

/// Prepara una connessione consegnata dal servizio.
fn open(
    handles: [Option<Handle>; 4],
    local: Option<SocketAddr>,
) -> Result<(Connection, Channel), Error> {
    let local = local.ok_or(Error::Unavailable)?;
    let (memory, other, channel) = map(handles)?;
    let connection = Connection {
        memory,
        outgoing: Sender::new(Direction::Outgoing),
        incoming: Receiver::new(Direction::Incoming),
        other,
        local,
        is_finished: false,
        calls: 0,
    };
    Ok((connection, channel))
}

/// Errore indicato da una risposta che non è quella attesa.
fn refusal(kind: u32, data: &[u8]) -> Error {
    (kind == reply::REFUSED)
        .then_some(data)
        .and_then(Refusal::decode)
        .map_or(Error::Unavailable, Error::Refused)
}

/// Nome in corso di traduzione.
#[derive(Debug)]
pub struct Lookup(Channel);

impl Lookup {
    /// Da attendere insieme ad altro, prima di [`Self::wait`].
    #[must_use]
    pub fn channel(&self) -> &Channel {
        &self.0
    }

    /// Attende l'esito, che arriva una volta sola. Se nessuno risponde il servizio rinuncia dopo 10
    /// secondi per ogni traduttore indicato dalla rete, al massimo tre.
    pub fn wait(&self, timeout: Option<Duration>) -> Result<Addresses, Error> {
        self.receive(reply::ADDRESSES, Addresses::decode, timeout)
    }

    /// Come [`Self::wait`], dopo [`Network::find_keys`]. Un errore diverso dal tempo scaduto non vuol dire che il sito non
    /// abbia chiavi: collegandosi lo stesso il nome si vedrebbe.
    pub fn wait_keys(&self, timeout: Option<Duration>) -> Result<Keys, Error> {
        self.receive(reply::KEYS, Keys::new, timeout)
    }

    fn receive<T>(
        &self,
        kind: u32,
        decode: impl FnOnce(&[u8]) -> Option<T>,
        timeout: Option<Duration>,
    ) -> Result<T, Error> {
        let mut answer = [0; MAX_LENGTH];
        let received = match self.0.receive(&mut answer, timeout) {
            Ok(received) if received.protocol == PROTOCOL => received,
            Err(CallError::TimedOut) => return Err(Error::TimedOut),
            _ => return Err(Error::Unavailable),
        };
        if received.kind != kind {
            return Err(refusal(received.kind, &answer[..received.length]));
        }
        decode(&answer[..received.length]).ok_or(Error::Unavailable)
    }
}

/// Connessione arrivata a una porta.
pub struct Accepted {
    pub connection: Connection,
    /// Come quello di [`Network::begin`].
    pub channel: Channel,
    pub remote: SocketAddr,
}

/// Porta TCP in ascolto, finché esiste. Le connessioni già accettate restano aperte.
#[derive(Debug)]
pub struct Listener {
    channel: Channel,
    port: u16,
}

impl Listener {
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Da attendere insieme ad altro, prima di [`Self::accept`].
    #[must_use]
    pub fn channel(&self) -> &Channel {
        &self.channel
    }

    /// Attende la prossima connessione. Più thread possono attendere insieme.
    pub fn accept(&self, timeout: Option<Duration>) -> Result<Accepted, Error> {
        let mut data = [0; 2 * ADDRESS_LENGTH];
        let received = match self.channel.receive(&mut data, timeout) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return Err(Error::TimedOut),
            Err(_) => return Err(Error::Unavailable),
        };
        let (local, remote) = data[..received.length]
            .split_at_checked(ADDRESS_LENGTH)
            .ok_or(Error::Unavailable)?;
        let remote = decode_address(remote).ok_or(Error::Unavailable)?;
        if (received.protocol, received.kind) != (PROTOCOL, reply::ACCEPTED) {
            return Err(Error::Unavailable);
        }
        let (connection, channel) = open(received.handles, decode_address(local))?;
        Ok(Accepted {
            connection,
            channel,
            remote,
        })
    }
}

/// Connessione TCP usata senza attendere: chi la usa riprova a ogni novità segnalata dal canale di
/// [`Network::begin`]. Alla fine il servizio invia i dati rimasti e la chiude. Si chiude anche insieme al
/// [`Network`] che l'ha aperta.
pub struct Connection {
    memory: Shared,
    outgoing: Sender,
    incoming: Receiver,
    /// Sveglia il servizio.
    other: Event,
    local: SocketAddr,
    is_finished: bool,
    calls: u32,
}

impl Connection {
    /// Indirizzo locale.
    #[must_use]
    pub fn local(&self) -> SocketAddr {
        self.local
    }

    /// Falso finché l'altra parte non risponde; [`Error::Closed`] se ha rifiutato o non lo farà più.
    pub fn is_ready(&self) -> Result<bool, Error> {
        match stream::state(&self.memory)? {
            State::Connecting => Ok(false),
            State::Closed => Err(Error::Closed),
            _ => Ok(true),
        }
    }

    /// Invia ciò per cui c'è posto e ne restituisce la quantità. `None` se bisogna attendere.
    pub fn send(&mut self, data: &[u8]) -> Result<Option<usize>, Error> {
        if data.is_empty() {
            return Ok(Some(0));
        }
        let state = stream::state(&self.memory)?;
        if self.is_finished || matches!(state, State::Finished | State::Closed) {
            return Err(Error::Closed);
        }
        let count = self.outgoing.push(&self.memory, data)?;
        if self.outgoing.take_signal() {
            self.notify()?;
        }
        Ok((count > 0).then_some(count))
    }

    /// Vero se c'è posto per altri dati. Se manca, il canale avvisa quando si libera.
    #[must_use]
    pub fn has_room(&self) -> bool {
        self.outgoing.room(&self.memory).is_ok_and(|room| room > 0)
    }

    /// Riceve i dati già arrivati e ne restituisce la quantità. `None` se bisogna attendere; zero se
    /// l'altra parte ha concluso l'invio, o se `target` è vuoto.
    pub fn receive(&mut self, target: &mut [u8]) -> Result<Option<usize>, Error> {
        let count = self.peek(target)?;
        if let Some(count @ 1..) = count {
            self.incoming.advance(&self.memory, count);
            if self.incoming.take_signal() {
                self.notify()?;
            }
        }
        Ok(count)
    }

    /// Come [`Self::receive`], ma i dati restano da leggere.
    pub fn peek(&self, target: &mut [u8]) -> Result<Option<usize>, Error> {
        if target.is_empty() {
            return Ok(Some(0));
        }
        // Lo stato va letto prima dei dati, che lo precedono.
        let state = stream::state(&self.memory)?;
        match (self.incoming.peek(&self.memory, target)?, state) {
            (0, State::Connecting | State::Open) => Ok(None),
            (0, State::Ended | State::Finished) => Ok(Some(0)),
            (0, State::Closed) => Err(Error::Closed),
            (count, _) => Ok(Some(count)),
        }
    }

    /// Conclude l'invio: l'altra parte riceve i dati rimasti e poi la fine. Si può ancora ricevere, ma
    /// non più inviare.
    pub fn finish(&mut self) -> Result<(), Error> {
        self.is_finished = true;
        stream::set_wish(&self.memory, Wish::Finish);
        self.notify()
    }

    /// Con `true` i dati partono subito, anche se pochi.
    pub fn set_prompt(&mut self, is_prompt: bool) -> Result<(), Error> {
        stream::set_prompt(&self.memory, is_prompt);
        self.notify()
    }

    /// Chiede un messaggio sul canale, per svegliare un altro thread del programma.
    pub fn call(&mut self) -> Result<(), Error> {
        self.calls = self.calls.wrapping_add(1);
        stream::set_calls(&self.memory, self.calls);
        self.notify()
    }

    fn notify(&self) -> Result<(), Error> {
        self.other.signal().map_err(|_| Error::Unavailable)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        stream::set_wish(&self.memory, Wish::Close);
        // Se il servizio non c'è più la connessione è già chiusa.
        let _ = self.notify();
    }
}

/// Porta UDP usata senza attendere: chi la usa riprova a ogni novità segnalata dal canale di
/// [`Network::bind`]. Alla fine il servizio invia i messaggi rimasti e la chiude. Si chiude anche insieme
/// al [`Network`] che l'ha aperta.
///
/// I messaggi possono perdersi, arrivare più volte o in un altro ordine.
pub struct Port {
    memory: Shared,
    outgoing: MessageSender,
    incoming: MessageReceiver,
    /// Sveglia il servizio.
    other: Event,
    number: u16,
}

impl Port {
    #[must_use]
    pub fn number(&self) -> u16 {
        self.number
    }

    /// Invia un messaggio. `None` se bisogna attendere.
    pub fn send(&mut self, data: &[u8], remote: SocketAddr) -> Result<Option<()>, Error> {
        let ip = remote.ip();
        let is_unused = match ip {
            IpAddr::V4(ip) => ip.is_loopback() && ip != Ipv4Addr::LOCALHOST,
            IpAddr::V6(ip) => ip.is_unicast_link_local(),
        };
        if remote.port() == 0 || ip.is_unspecified() || ip.is_multicast() || is_unused {
            return Err(Error::Refused(Refusal::Address));
        }
        if data.len() > max_message(ip) {
            return Err(Error::Length);
        }
        if !Reach::read(&self.memory).contains(ip) {
            return Err(Error::Refused(Refusal::NoAddress));
        }
        let is_sent = self.outgoing.push(&self.memory, data, remote)?;
        if self.outgoing.take_signal() {
            self.notify()?;
        }
        Ok(is_sent.then_some(()))
    }

    /// Riceve un messaggio: ne restituisce lunghezza e mittente. Ciò che non entra in `target` va perso.
    /// `None` se bisogna attendere.
    pub fn receive(&mut self, target: &mut [u8]) -> Result<Option<(usize, SocketAddr)>, Error> {
        let mut data = [0; MAX_MESSAGE];
        let Some((length, remote)) = self.incoming.peek(&self.memory, &mut data)? else {
            return Ok(None);
        };
        self.incoming.advance(&self.memory, length);
        if self.incoming.take_signal() {
            self.notify()?;
        }
        Ok(Some((copy(&data[..length], target), remote)))
    }

    /// Come [`Self::receive`], ma il messaggio resta da leggere.
    pub fn peek(&self, target: &mut [u8]) -> Result<Option<(usize, SocketAddr)>, Error> {
        let mut data = [0; MAX_MESSAGE];
        let received = self.incoming.peek(&self.memory, &mut data)?;
        Ok(received.map(|(length, remote)| (copy(&data[..length], target), remote)))
    }

    fn notify(&self) -> Result<(), Error> {
        self.other.signal().map_err(|_| Error::Unavailable)
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        stream::set_wish(&self.memory, Wish::Close);
        // Se il servizio non c'è più la porta è già chiusa.
        let _ = self.notify();
    }
}

/// Copia ciò che entra e ne restituisce la quantità.
fn copy(source: &[u8], target: &mut [u8]) -> usize {
    let length = source.len().min(target.len());
    target[..length].copy_from_slice(&source[..length]);
    length
}

/// Connessione TCP usata da un solo thread, che attende quando serve.
pub struct Stream {
    connection: Connection,
    channel: Channel,
}

impl Stream {
    /// Invia dati, attendendo se non c'è posto, e ne restituisce la quantità accettata, mai zero se
    /// `data` non è vuoto.
    pub fn send(&mut self, data: &[u8], timeout: Option<Duration>) -> Result<usize, Error> {
        self.wait_until(timeout, |connection| connection.send(data))
    }

    /// Riceve dati, attendendo se non ce ne sono, e ne restituisce la quantità. Zero indica che l'altra
    /// parte ha concluso l'invio, o che `target` è vuoto.
    pub fn receive(
        &mut self,
        target: &mut [u8],
        timeout: Option<Duration>,
    ) -> Result<usize, Error> {
        self.wait_until(timeout, |connection| connection.receive(target))
    }

    /// Come [`Connection::finish`].
    pub fn finish(&mut self) -> Result<(), Error> {
        self.connection.finish()
    }

    /// Ripete `action` a ogni novità finché non restituisce un valore.
    fn wait_until<T>(
        &mut self,
        timeout: Option<Duration>,
        mut action: impl FnMut(&mut Connection) -> Result<Option<T>, Error>,
    ) -> Result<T, Error> {
        let end = timeout.map(|timeout| nova_rt::now().saturating_add(timeout));
        loop {
            if let Some(value) = action(&mut self.connection)? {
                return Ok(value);
            }
            let left = end.map(|end| end.saturating_sub(nova_rt::now()));
            match self.channel.receive(&mut [], left) {
                Ok(_) => {}
                Err(CallError::TimedOut) => return Err(Error::TimedOut),
                // Il servizio può averne scritto il motivo prima di lasciare la connessione.
                Err(_) => return action(&mut self.connection)?.ok_or(Error::Unavailable),
            }
        }
    }
}

//! Prese di rete, realizzate con il servizio di rete di NOVA OS.
//!
//! Le domande per tradurre i nomi, che le librerie C inviano da sé al computer stesso, non escono da qui:
//! diventano richieste al servizio, che conosce i traduttori della rete.

use alloc::rc::Rc;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use core::time::Duration;

use nova_audio_client as audio;
use nova_display_client::Display;
use nova_file_choice::Pending;
use nova_linux_abi::{Errno, Failure, Question};
use nova_net_client::{Accepted, Connection, Error, Listener, Lookup, Network, Port, Refusal};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};

use crate::files::{BROKEN, ENDED, HUNG_UP, INPUT, OUTPUT};

/// Porta a cui rispondono i traduttori dei nomi.
const NAMES: u16 = 53;
/// Domande senza risposta di una presa. Le successive si perdono, come può accadere su una rete.
const MAX_QUESTIONS: usize = 16;
/// Più di un messaggio UDP qualsiasi.
const MAX_MESSAGE: usize = 2048;

pub(crate) struct Socket {
    pub(crate) is_ipv6: bool,
    pub(crate) is_stream: bool,
    /// Attese massime chieste dal programma, in lettura e in scrittura.
    pub(crate) timeouts: [Cell<Option<Duration>>; 2],
    /// Errore di una connessione iniziata senza attendere, che il programma chiede dopo.
    error: Cell<Option<Errno>>,
    state: RefCell<State>,
}

enum State {
    /// Non ancora collegata, con l'eventuale indirizzo locale chiesto dal programma.
    New(Option<SocketAddr>),
    Stream(Stream),
    Listening(Rc<Listener>, SocketAddr),
    Messages(Messages),
}

struct Stream {
    connection: Connection,
    news: News,
    remote: SocketAddr,
    /// Il programma sa già che è pronta.
    is_ready: bool,
    /// Il programma non vuole più ricevere.
    is_deaf: bool,
}

#[derive(Default)]
struct Messages {
    port: Option<(Port, News)>,
    local: Option<SocketAddr>,
    remote: Option<SocketAddr>,
    questions: Vec<(SocketAddr, Reply)>,
}

enum Reply {
    Waiting(Question, Rc<Lookup>),
    Ready(Vec<u8>),
}

/// Avvisi del servizio su una connessione o una porta.
struct News {
    channel: Rc<Channel>,
    /// Il servizio l'ha lasciata: non cambierà più.
    is_over: bool,
}

/// Ciò che si può attendere di una presa. Resta valido anche se intanto un altro thread la chiude.
pub(crate) enum Waited {
    Channel(Rc<Channel>),
    Display(Rc<Display>),
    Listener(Rc<Listener>),
    Lookup(Rc<Lookup>),
    /// Di un dispositivo audio.
    Sound(Arc<audio::News>),
    /// Il file scelto dall'utente.
    Choice(Rc<Pending>),
}

impl Waited {
    pub(crate) fn handles(&self) -> [Option<&Handle>; 2] {
        let channel = match self {
            Self::Channel(channel) => channel,
            Self::Display(display) => &display.0,
            Self::Listener(listener) => listener.channel(),
            Self::Lookup(lookup) => lookup.channel(),
            Self::Sound(news) => return news.handles().map(Some),
            Self::Choice(pending) => return [Some(pending.handle()), None],
        };
        [Some(&channel.0), None]
    }
}

fn convert(error: Error) -> Errno {
    match error {
        Error::Refused(refusal) => match refusal {
            Refusal::Request | Refusal::Name | Refusal::NotFound => Errno::Invalid,
            Refusal::NoAddress => Errno::Unreachable,
            Refusal::Address => Errno::AddressNotAvailable,
            Refusal::Full => Errno::NoBuffers,
            Refusal::Denied => Errno::Access,
            Refusal::InUse => Errno::AddressInUse,
        },
        Error::Unavailable => Errno::NetworkDown,
        Error::Closed => Errno::Reset,
        Error::TimedOut => Errno::TimedOut,
        Error::Length => Errno::MessageSize,
    }
}

impl News {
    fn new(channel: Channel) -> Self {
        Self {
            channel: Rc::new(channel),
            is_over: false,
        }
    }

    /// Toglie gli avvisi già arrivati. Poi va controllato di nuovo ciò di cui avvisano. `changed` diventa vero se
    /// altri thread potrebbero attenderli.
    fn take(&mut self, changed: &Cell<bool>) {
        while !self.is_over {
            match self.channel.receive(&mut [], Some(Duration::ZERO)) {
                Ok(_) => changed.set(true),
                Err(CallError::TimedOut) => break,
                Err(_) => {
                    self.is_over = true;
                    changed.set(true);
                }
            }
        }
    }

    /// Esegue `action`; se deve attendere, di nuovo dopo aver tolto gli avvisi.
    fn attempt<T>(
        &mut self,
        changed: &Cell<bool>,
        mut action: impl FnMut() -> Result<Option<T>, Error>,
    ) -> Result<T, Errno> {
        if let Some(value) = action().map_err(convert)? {
            return Ok(value);
        }
        self.take(changed);
        match action().map_err(convert)? {
            Some(value) => Ok(value),
            None if self.is_over => Err(Errno::Reset),
            None => Err(Errno::TryAgain),
        }
    }
}

fn unspecified(is_ipv6: bool) -> IpAddr {
    if is_ipv6 {
        Ipv6Addr::UNSPECIFIED.into()
    } else {
        Ipv4Addr::UNSPECIFIED.into()
    }
}

/// Un indirizzo assente indica questo computer, come su Linux.
fn destination(remote: SocketAddr) -> SocketAddr {
    let ip = match remote.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
        ip => ip,
    };
    SocketAddr::new(ip, remote.port())
}

impl Reply {
    /// `None` se la domanda non si capisce: resta senza risposta.
    fn new(network: &Network, question: &[u8]) -> Option<Self> {
        let question = Question::read(question)?;
        let is_own = question.name.eq_ignore_ascii_case("localhost");
        if question.is_ipv6.is_none() || is_own {
            let own = [Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()];
            return Some(Self::Ready(question.answer(Ok(&own))));
        }
        Some(match network.resolve(&question.name) {
            Ok(lookup) => Self::Waiting(question, Rc::new(lookup)),
            Err(error) => Self::Ready(question.answer(Err(failure(error)))),
        })
    }

    /// Risposta, se è già arrivata.
    fn check(&mut self) -> Option<&[u8]> {
        if let Self::Waiting(question, lookup) = self {
            let answer = match lookup.wait(Some(Duration::ZERO)) {
                Err(Error::TimedOut) => return None,
                Ok(addresses) => question.answer(Ok(addresses.as_slice())),
                Err(error) => question.answer(Err(failure(error))),
            };
            *self = Self::Ready(answer);
        }
        match self {
            Self::Ready(answer) => Some(answer),
            Self::Waiting(..) => None,
        }
    }
}

fn failure(error: Error) -> Failure {
    match error {
        Error::Refused(Refusal::Name | Refusal::NotFound) => Failure::NotFound,
        _ => Failure::Unavailable,
    }
}

impl Messages {
    /// Apre la porta alla prima necessità: chi traduce solo nomi non ne ha bisogno.
    fn port(&mut self, network: &Network, is_ipv6: bool) -> Result<&mut (Port, News), Errno> {
        if self.port.is_none() {
            let any = SocketAddr::new(unspecified(is_ipv6), 0);
            let (port, channel) = network.bind(self.local.unwrap_or(any)).map_err(convert)?;
            self.port = Some((port, News::new(channel)));
        }
        self.port.as_mut().ok_or(Errno::NoBuffers)
    }

    fn send(
        &mut self,
        network: &Network,
        is_ipv6: bool,
        data: &[u8],
        remote: SocketAddr,
        changed: &Cell<bool>,
    ) -> Result<usize, Errno> {
        if remote.ip().is_loopback() && remote.port() == NAMES {
            if self.questions.len() < MAX_QUESTIONS
                && let Some(reply) = Reply::new(network, data)
            {
                self.questions.push((remote, reply));
                changed.set(true);
            }
            return Ok(data.len());
        }
        let (port, news) = self.port(network, is_ipv6)?;
        news.attempt(changed, || port.send(data, remote))?;
        Ok(data.len())
    }

    /// Un messaggio e chi lo ha inviato. Con `peeks` resta da leggere.
    fn receive(
        &mut self,
        network: &Network,
        is_ipv6: bool,
        peeks: bool,
        changed: &Cell<bool>,
    ) -> Result<(Vec<u8>, SocketAddr), Errno> {
        let mut questions = self.questions.iter_mut().enumerate();
        let ready = questions.find_map(|(index, (remote, reply))| {
            let answer = reply.check()?;
            Some((index, (answer.to_vec(), *remote)))
        });
        if let Some((index, message)) = ready {
            if !peeks {
                self.questions.remove(index);
            }
            return Ok(message);
        }
        if self.port.is_none() && !self.questions.is_empty() {
            return Err(Errno::TryAgain);
        }
        let wanted = self.remote;
        let (port, news) = self.port(network, is_ipv6)?;
        let mut data = vec![0; MAX_MESSAGE];
        loop {
            let (length, remote) = news.attempt(changed, || port.peek(&mut data))?;
            // Una presa collegata riceve solo dall'altra.
            let is_accepted = wanted.is_none_or(|wanted| wanted == remote);
            if !peeks || !is_accepted {
                port.receive(&mut []).map_err(convert)?;
            }
            if is_accepted {
                data.truncate(length);
                return Ok((data, remote));
            }
        }
    }
}

impl Stream {
    /// Controlla se l'altra parte ha risposto.
    fn check(&mut self, changed: &Cell<bool>) -> Result<(), Errno> {
        if self.is_ready {
            return Ok(());
        }
        let connection = &self.connection;
        let result = self
            .news
            .attempt(changed, || Ok(connection.is_ready()?.then_some(())));
        self.is_ready = result.is_ok();
        result.map_err(|error| match error {
            Errno::Reset => Errno::Refused,
            error => error,
        })
    }

    fn events(&mut self, changed: &Cell<bool>) -> u16 {
        self.news.take(changed);
        let mut events = match self.connection.peek(&mut [0]) {
            Ok(None) if self.news.is_over => INPUT | ENDED | HUNG_UP,
            Ok(None) => 0,
            Ok(Some(0)) => INPUT | ENDED,
            Ok(Some(_)) => INPUT,
            Err(_) => INPUT | ENDED | HUNG_UP | BROKEN,
        };
        if self.is_deaf {
            events |= INPUT;
        }
        if events & HUNG_UP != 0 || self.connection.has_room() {
            events |= OUTPUT;
        }
        events
    }
}

impl Socket {
    pub(crate) fn new(is_ipv6: bool, is_stream: bool) -> Self {
        let state = if is_stream {
            State::New(None)
        } else {
            State::Messages(Messages::default())
        };
        Self::with_state(is_ipv6, is_stream, state)
    }

    fn with_state(is_ipv6: bool, is_stream: bool, state: State) -> Self {
        Self {
            is_ipv6,
            is_stream,
            timeouts: [const { Cell::new(None) }; 2],
            error: Cell::new(None),
            state: RefCell::new(state),
        }
    }

    pub(crate) fn is_listening(&self) -> bool {
        matches!(*self.state.borrow(), State::Listening(..))
    }

    pub(crate) fn take_error(&self) -> Option<Errno> {
        self.error.take()
    }

    pub(crate) fn bind(&self, network: &Network, local: SocketAddr) -> Result<(), Errno> {
        match &mut *self.state.borrow_mut() {
            State::New(old @ None) => *old = Some(local),
            State::Messages(messages) if messages.local.is_none() && messages.port.is_none() => {
                messages.local = Some(local);
                // Un errore su una porta precisa interessa subito al programma.
                if local.port() != 0
                    && let Err(error) = messages.port(network, self.is_ipv6)
                {
                    messages.local = None;
                    return Err(error);
                }
            }
            _ => return Err(Errno::Invalid),
        }
        Ok(())
    }

    /// Attendere non spetta a questa funzione: [`Errno::InProgress`] la prima volta, poi [`Errno::Already`].
    pub(crate) fn connect(
        &self,
        network: &Network,
        remote: Option<SocketAddr>,
        changed: &Cell<bool>,
    ) -> Result<(), Errno> {
        let mut state = self.state.borrow_mut();
        let remote = remote.map(destination);
        if let Some(remote) = remote
            && remote.is_ipv6()
            && !self.is_ipv6
        {
            return Err(Errno::NoFamily);
        }
        match &mut *state {
            State::Messages(messages) => {
                if let Some(remote) = remote {
                    local_address(network, remote)?;
                }
                messages.remote = remote;
                Ok(())
            }
            State::New(_) => {
                let remote = remote.ok_or(Errno::Invalid)?;
                let (connection, channel) = network.begin(remote).map_err(convert)?;
                *state = State::Stream(Stream {
                    connection,
                    news: News::new(channel),
                    remote,
                    is_ready: false,
                    is_deaf: false,
                });
                Err(Errno::InProgress)
            }
            State::Stream(stream) if stream.is_ready => Err(Errno::AlreadyConnected),
            State::Stream(stream) => match stream.check(changed) {
                Err(Errno::TryAgain) => Err(Errno::Already),
                Ok(()) => Ok(()),
                Err(error) => {
                    self.error.set(None);
                    *state = State::New(None);
                    Err(error)
                }
            },
            State::Listening(..) => Err(Errno::AlreadyConnected),
        }
    }

    pub(crate) fn listen(&self, network: &Network) -> Result<(), Errno> {
        let mut state = self.state.borrow_mut();
        match &*state {
            State::New(local) => {
                let any = SocketAddr::new(unspecified(self.is_ipv6), 0);
                let mut local = local.unwrap_or(any);
                let listener = network.listen(local).map_err(convert)?;
                local.set_port(listener.port());
                *state = State::Listening(Rc::new(listener), local);
                Ok(())
            }
            // Cambia solo il numero di connessioni in attesa, che qui decide il servizio.
            State::Listening(..) => Ok(()),
            State::Stream(_) => Err(Errno::Invalid),
            State::Messages(_) => Err(Errno::NotSupported),
        }
    }

    /// Prossima connessione arrivata e il suo indirizzo.
    pub(crate) fn accept(&self) -> Result<(Self, SocketAddr), Errno> {
        let State::Listening(listener, _) = &*self.state.borrow() else {
            return Err(Errno::Invalid);
        };
        let Accepted {
            connection,
            channel,
            remote,
        } = match listener.accept(Some(Duration::ZERO)) {
            Ok(accepted) => accepted,
            Err(Error::TimedOut) => return Err(Errno::TryAgain),
            Err(error) => return Err(convert(error)),
        };
        let stream = Stream {
            connection,
            news: News::new(channel),
            remote,
            is_ready: true,
            is_deaf: false,
        };
        let socket = Self::with_state(self.is_ipv6, true, State::Stream(stream));
        Ok((socket, remote))
    }

    pub(crate) fn local(&self, network: &Network) -> Result<SocketAddr, Errno> {
        let any = SocketAddr::new(unspecified(self.is_ipv6), 0);
        match &mut *self.state.borrow_mut() {
            State::New(local) => Ok(local.unwrap_or(any)),
            State::Stream(stream) => Ok(stream.connection.local()),
            State::Listening(_, local) => Ok(*local),
            State::Messages(messages) => {
                if messages.local.is_none() && messages.remote.is_none() {
                    return Ok(any);
                }
                let number = messages.port(network, self.is_ipv6)?.0.number();
                let mut local = messages.local.unwrap_or(any);
                if local.ip().is_unspecified()
                    && let Some(remote) = messages.remote
                {
                    local = SocketAddr::new(local_address(network, remote)?, 0);
                }
                local.set_port(number);
                Ok(local)
            }
        }
    }

    pub(crate) fn remote(&self) -> Result<SocketAddr, Errno> {
        match &*self.state.borrow() {
            State::Stream(stream) if stream.is_ready => Some(stream.remote),
            State::Messages(messages) => messages.remote,
            _ => None,
        }
        .ok_or(Errno::NotConnected)
    }

    pub(crate) fn send(
        &self,
        network: &Network,
        data: &[u8],
        remote: Option<SocketAddr>,
        changed: &Cell<bool>,
    ) -> Result<usize, Errno> {
        match &mut *self.state.borrow_mut() {
            State::Stream(stream) => {
                match stream.check(changed) {
                    Err(Errno::TryAgain) => return Err(Errno::TryAgain),
                    Err(_) => return Err(Errno::Pipe),
                    Ok(()) => {}
                }
                let connection = &mut stream.connection;
                let result = stream.news.attempt(changed, || connection.send(data));
                result.map_err(|error| match error {
                    Errno::Reset => Errno::Pipe,
                    error => error,
                })
            }
            State::Messages(messages) => {
                let remote = remote.or(messages.remote);
                let remote = destination(remote.ok_or(Errno::DestinationRequired)?);
                if remote.is_ipv6() && !self.is_ipv6 {
                    return Err(Errno::NoFamily);
                }
                messages.send(network, self.is_ipv6, data, remote, changed)
            }
            State::New(_) | State::Listening(..) => Err(Errno::Pipe),
        }
    }

    /// Byte di una connessione, o di un solo messaggio, di cui si perde il resto.
    pub(crate) fn receive(
        &self,
        network: &Network,
        target: &mut [u8],
        peeks: bool,
        changed: &Cell<bool>,
    ) -> Result<usize, Errno> {
        match &mut *self.state.borrow_mut() {
            State::Stream(stream) => {
                stream.check(changed)?;
                if stream.is_deaf {
                    return Ok(0);
                }
                let connection = &mut stream.connection;
                stream.news.attempt(changed, || {
                    if peeks {
                        connection.peek(target)
                    } else {
                        connection.receive(target)
                    }
                })
            }
            State::Messages(messages) => {
                let (data, _) = messages.receive(network, self.is_ipv6, peeks, changed)?;
                let count = data.len().min(target.len());
                target[..count].copy_from_slice(&data[..count]);
                Ok(count)
            }
            State::New(_) | State::Listening(..) => Err(Errno::NotConnected),
        }
    }

    /// Un messaggio intero e chi lo ha inviato.
    pub(crate) fn receive_message(
        &self,
        network: &Network,
        peeks: bool,
        changed: &Cell<bool>,
    ) -> Result<(Vec<u8>, SocketAddr), Errno> {
        match &mut *self.state.borrow_mut() {
            State::Messages(messages) => messages.receive(network, self.is_ipv6, peeks, changed),
            _ => Err(Errno::Invalid),
        }
    }

    /// Smette di ricevere, di inviare o entrambi.
    pub(crate) fn shut_down(&self, receives: bool, sends: bool) -> Result<(), Errno> {
        match &mut *self.state.borrow_mut() {
            State::Stream(stream) if stream.is_ready => {
                stream.is_deaf |= receives;
                if sends {
                    stream.connection.finish().map_err(convert)?;
                }
                Ok(())
            }
            _ => Err(Errno::NotConnected),
        }
    }

    pub(crate) fn set_prompt(&self, is_prompt: bool) -> Result<(), Errno> {
        match &mut *self.state.borrow_mut() {
            State::Stream(stream) => stream.connection.set_prompt(is_prompt).map_err(convert),
            // Le connessioni non ancora iniziate usano l'opzione predefinita, che cambia solo i tempi.
            _ => Ok(()),
        }
    }

    /// Byte che si possono già leggere, o almeno una parte.
    pub(crate) fn available(
        &self,
        network: &Network,
        changed: &Cell<bool>,
    ) -> Result<usize, Errno> {
        let mut data = vec![0; 32 * 1024];
        match self.receive(network, &mut data, true, changed) {
            Err(Errno::TryAgain) => Ok(0),
            result => result,
        }
    }

    /// Ciò che si può fare senza attendere, nel formato di `poll`.
    pub(crate) fn events(&self, network: &Network, changed: &Cell<bool>) -> u16 {
        let is_ready = |result: Result<(), Errno>| result != Err(Errno::TryAgain);
        match &mut *self.state.borrow_mut() {
            State::New(_) => OUTPUT | HUNG_UP,
            State::Listening(listener, _) => {
                let handle = &listener.channel().0;
                if nova_rt::ipc::wait(&[handle], Some(Duration::ZERO)).is_ok() {
                    INPUT
                } else {
                    0
                }
            }
            State::Stream(stream) => match stream.check(changed) {
                Ok(()) => stream.events(changed),
                Err(Errno::TryAgain) => 0,
                Err(error) => {
                    self.error.set(Some(error));
                    INPUT | OUTPUT | ENDED | HUNG_UP | BROKEN
                }
            },
            State::Messages(messages) => {
                let result = messages.receive(network, self.is_ipv6, true, changed);
                OUTPUT | if is_ready(result.map(drop)) { INPUT } else { 0 }
            }
        }
    }

    /// Gli oggetti che avvisano di ogni novità.
    pub(crate) fn waited(&self, list: &mut Vec<Waited>) {
        match &*self.state.borrow() {
            State::New(_) => {}
            State::Stream(stream) => {
                list.push(Waited::Channel(Rc::clone(&stream.news.channel)));
            }
            State::Listening(listener, _) => list.push(Waited::Listener(Rc::clone(listener))),
            State::Messages(messages) => {
                if let Some((_, news)) = &messages.port {
                    list.push(Waited::Channel(Rc::clone(&news.channel)));
                }
                for (_, reply) in &messages.questions {
                    if let Reply::Waiting(_, lookup) = reply {
                        list.push(Waited::Lookup(Rc::clone(lookup)));
                    }
                }
            }
        }
    }
}

/// Indirizzo di questo computer da cui partono i messaggi per `remote`.
fn local_address(network: &Network, remote: SocketAddr) -> Result<IpAddr, Errno> {
    if remote.ip().is_loopback() {
        return Ok(destination(SocketAddr::new(unspecified(remote.is_ipv6()), 0)).ip());
    }
    let status = network.status().map_err(convert)?;
    let address = match remote.ip() {
        IpAddr::V4(_) => status.address.map(|(address, _)| address.into()),
        IpAddr::V6(_) => status
            .addresses_v6
            .into_iter()
            .flatten()
            .next()
            .map(IpAddr::from),
    };
    address.ok_or(Errno::Unreachable)
}

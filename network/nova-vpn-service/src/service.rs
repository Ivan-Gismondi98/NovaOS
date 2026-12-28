//! Richieste dei programmi e ricerca del server.

use std::net::SocketAddr;
use std::time::Duration;

use nova_net_client::{Error as NetworkError, Lookup, Network, Refusal};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};
use nova_rt::memory::SharedMemory;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
use nova_vpn_protocol::{
    Failure, MAX_CONFIGURATION, PROTOCOL, Phase, Reply as Answer, Request as Question, State,
};
use nova_wireguard::{Configuration, Host};
use zeroize::Zeroizing;

use crate::link::Link;

/// Tempo concesso ai servizi dei nomi.
const SEARCH: Duration = Duration::from_secs(35);

pub struct Vpn {
    network: Option<Network>,
    configuration: Option<Configuration>,
    activity: Activity,
    /// Il servizio di rete tiene fermo il traffico, per una VPN iniziata prima che questo programma si interrompesse.
    is_blocked: bool,
    failure: Option<Failure>,
}

enum Activity {
    Idle,
    /// Traduzione del nome del server, e quando rinunciare.
    Searching(Lookup, Duration),
    Running(Box<Link>),
}

impl Service for Vpn {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = false;
    type Client = ();
    type Error = CallError;

    fn start(manager: &mut Manager, _: Resources) -> Result<Self, CallError> {
        let network = connect(manager)?;
        let is_blocked = network.as_ref().is_some_and(is_blocked);
        Ok(Self {
            network,
            configuration: None,
            activity: Activity::Idle,
            is_blocked,
            failure: None,
        })
    }

    fn connect(&mut self, _: &str) -> Option<()> {
        Some(())
    }

    fn handle(
        &mut self,
        manager: &mut Manager,
        (): &mut (),
        mut request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<()>, CallError> {
        let question = Question::decode(request.kind, &buffer[..request.length]);
        let answer = match question {
            Some(Question::Share) => Answer::Shared,
            Some(Question::Prepare(length)) => self.prepare(request.handles[0].take(), length),
            Some(Question::Connect) => answer(self.begin(manager)?),
            Some(Question::Disconnect) => answer(self.end(manager)?),
            Some(Question::State) => Answer::State(self.state()),
            None => Answer::Refused(Failure::Request),
        };
        let (kind, length) = answer.encode(buffer);
        Ok(Reply {
            length,
            share: matches!(answer, Answer::Shared).then_some(()),
            ..Reply::new(kind)
        })
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        let lookup = match &self.activity {
            Activity::Searching(lookup, _) => Some(&lookup.channel().0),
            _ => None,
        };
        let link = match &self.activity {
            Activity::Running(link) => Some(link.channels()),
            _ => None,
        };
        lookup.into_iter().chain(link.into_iter().flatten())
    }

    fn timeout(&mut self) -> Option<Duration> {
        let now = nova_rt::now();
        match &self.activity {
            Activity::Idle => None,
            Activity::Searching(_, end) => Some(end.saturating_sub(now)),
            Activity::Running(link) => Some(link.timeout(now)),
        }
    }

    fn update(&mut self, manager: &mut Manager) -> Result<(), CallError> {
        let now = nova_rt::now();
        if let Activity::Searching(lookup, end) = &self.activity {
            let result = match lookup.wait(Some(Duration::ZERO)) {
                Err(NetworkError::TimedOut) if now < *end => return Ok(()),
                result => result,
            };
            self.activity = Activity::Idle;
            let result = match result {
                Ok(addresses) => self.start_link(addresses.as_slice().first().copied()),
                Err(NetworkError::Unavailable) => {
                    self.network = None;
                    Err(Failure::Unavailable)
                }
                Err(_) => Err(Failure::ServerName),
            };
            self.failure = result.err();
        }
        let Activity::Running(link) = &mut self.activity else {
            return Ok(());
        };
        if !link.work(now) {
            self.network = None;
        }
        if link.needs_network(now) {
            if self.network.is_none() {
                self.network = connect(manager)?;
            }
            if let Some(configuration) = &self.configuration {
                link.restore(self.network.as_ref(), configuration);
            }
        }
        Ok(())
    }
}

impl Vpn {
    /// Legge una configurazione. Una in uso non si può sostituire: prima bisogna scollegarsi.
    fn prepare(&mut self, memory: Option<Handle>, length: u32) -> Answer {
        if !matches!(self.activity, Activity::Idle) {
            return Answer::Refused(Failure::Request);
        }
        let mapping = memory.and_then(|memory| SharedMemory(memory).map(false).ok());
        let Some(mapping) = mapping.filter(|mapping| mapping.length() == MAX_CONFIGURATION) else {
            return Answer::Refused(Failure::Request);
        };
        let mut text = Zeroizing::new(vec![0; length as usize]);
        mapping.read(0, &mut text);
        self.failure = None;
        // Chi sbaglia file non deve collegarsi con quello di prima.
        self.configuration = None;
        match Configuration::parse(&text) {
            Ok(configuration) => {
                self.configuration = Some(configuration);
                Answer::Done
            }
            Err(error) => Answer::Invalid(error.line.unwrap_or(0) as u32),
        }
    }

    /// Inizia il collegamento, o ripete lo scambio delle chiavi se è già in corso.
    fn begin(&mut self, manager: &mut Manager) -> Result<Result<(), Failure>, CallError> {
        let Some(configuration) = &self.configuration else {
            return Ok(Err(Failure::Request));
        };
        match &mut self.activity {
            Activity::Idle => {}
            Activity::Searching(..) => return Ok(Ok(())),
            Activity::Running(link) => {
                link.greet();
                return Ok(Ok(()));
            }
        }
        self.failure = None;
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
        let name = match &configuration.peer.endpoint.host {
            Host::Address(address) => {
                let address = *address;
                return Ok(self.start_link(Some(address)));
            }
            Host::Name(name) => name,
        };
        Ok(match network.resolve(name) {
            Ok(lookup) => {
                self.activity = Activity::Searching(lookup, nova_rt::now() + SEARCH);
                Ok(())
            }
            Err(NetworkError::Refused(Refusal::NoAddress)) => Err(Failure::NoNetwork),
            Err(NetworkError::Refused(Refusal::Name)) => Err(Failure::ServerName),
            Err(_) => Err(Failure::Unavailable),
        })
    }

    fn start_link(&mut self, address: Option<std::net::IpAddr>) -> Result<(), Failure> {
        let (Some(network), Some(configuration)) = (&self.network, &self.configuration) else {
            return Err(Failure::Unavailable);
        };
        let address = address.ok_or(Failure::ServerName)?;
        let server = SocketAddr::new(address, configuration.peer.endpoint.port);
        let link = Link::start(network, configuration, server)?;
        self.activity = Activity::Running(Box::new(link));
        self.is_blocked = false;
        Ok(())
    }

    /// Conclude il collegamento. Le chiavi si azzerano comunque, anche se la rete non si può riaprire.
    fn end(&mut self, manager: &mut Manager) -> Result<Result<(), Failure>, CallError> {
        self.is_blocked |= matches!(self.activity, Activity::Running(_));
        self.activity = Activity::Idle;
        self.configuration = None;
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
        let phase = match &self.activity {
            Activity::Running(link) => return link.state(nova_rt::now()),
            Activity::Searching(..) => Phase::Searching,
            Activity::Idle if self.is_blocked => Phase::Blocked,
            Activity::Idle if self.configuration.is_some() => Phase::Ready,
            Activity::Idle => Phase::Empty,
        };
        let configuration = self.configuration.as_ref();
        State {
            phase,
            failure: self.failure,
            is_exclusive: configuration.is_some_and(Configuration::carries_everything),
            ..State::default()
        }
    }
}

fn answer(result: Result<(), Failure>) -> Answer {
    match result {
        Ok(()) => Answer::Done,
        Err(failure) => Answer::Refused(failure),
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

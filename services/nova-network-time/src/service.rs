//! Il servizio: segue le scelte dell'amministratore e affida ogni tentativo a un altro thread, per rispondere intanto al
//! gestore.

use std::fs;
use std::io;
use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;
use std::time::Duration;

use nova_clock_client::network::{Failure, choose};
use nova_clock_client::{Clock, Error as ClockError, Request as ClockRequest};
use nova_net_client::Network;
use nova_rt::CallError;
use nova_rt::ipc::{Event, Handle};
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
use nova_tls::Client;

use crate::{Schedule, source};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
/// Dopo un'interruzione del servizio dell'orologio.
const RECONNECT: Duration = Duration::from_secs(5);
const AUTHORITIES: &str = "/autorita";

pub struct Follower {
    client: Client,
    /// Il servizio dell'orologio, e l'evento con cui avvisa che i server sono cambiati.
    clock: Option<(Clock, Event)>,
    servers: Vec<String>,
    schedule: Schedule,
    work: Option<Work>,
}

/// Un tentativo in corso.
struct Work {
    servers: Vec<String>,
    /// Segnalato alla fine.
    end: Arc<Event>,
    result: Receiver<Result<i64, Failure>>,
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

impl Service for Follower {
    /// Nessuno può chiedere nulla a questo servizio.
    const PROTOCOL: u32 = 0;
    const HAS_RESOURCES: bool = true;
    type Client = ();
    type Error = Problem;

    fn start(_: &mut Manager, [folder, ..]: Resources) -> Result<Self, Problem> {
        Ok(Self {
            client: client(folder).map_err(Problem::Authorities)?,
            clock: None,
            servers: Vec::new(),
            schedule: Schedule::default(),
            work: None,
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
        let changes = self.clock.iter().map(|(_, changes)| &changes.0);
        changes.chain(self.work.iter().map(|work| &work.end.0))
    }

    fn signaled(&mut self, event: usize) {
        // Il primo, se c'è, riguarda i server: si leggono da capo.
        if event == 0 && self.clock.is_some() {
            self.read_servers();
        }
    }

    fn timeout(&mut self) -> Option<Duration> {
        if self.clock.is_none() {
            return Some(RECONNECT);
        }
        let is_waiting = self.work.is_none() && !self.servers.is_empty();
        is_waiting.then(|| self.schedule.time_left(nova_rt::now()))
    }

    fn update(&mut self, manager: &mut Manager) -> Result<(), Problem> {
        if self.clock.is_none() {
            let clock = manager.connect(nova_clock_client::SERVICE)?.map(Clock);
            let follow = |clock: Clock| Some((clock.follow(TIMEOUT).ok()?, clock));
            self.clock = clock.and_then(follow).map(|(event, clock)| (clock, event));
            self.read_servers();
        }
        self.finish_work();
        let is_time = self.schedule.time_left(nova_rt::now()).is_zero();
        if self.work.is_none() && !self.servers.is_empty() && is_time {
            // Un canale nuovo ogni volta: il servizio della rete può essere ripartito.
            let network = manager.connect(nova_net_client::SERVICE)?.map(Network);
            self.work = Some(self.begin(network)?);
        }
        Ok(())
    }
}

impl Follower {
    fn read_servers(&mut self) {
        let state = self.clock.as_ref().map(|(clock, _)| clock.network(TIMEOUT));
        let servers = match state {
            Some(Ok(state)) => state.servers,
            // Senza sapere che cosa vuole l'amministratore non si contatta nessuno.
            _ => {
                self.clock = None;
                String::new()
            }
        };
        self.servers = servers.split_whitespace().map(Into::into).collect();
        self.schedule.restart();
    }

    fn begin(&self, network: Option<Network>) -> Result<Work, CallError> {
        let (sender, result) = channel();
        let end = Arc::new(Event::new()?);
        let done = Arc::clone(&end);
        let (client, servers) = (self.client.clone(), self.servers.clone());
        thread::spawn(move || {
            let answers: Vec<_> = servers
                .iter()
                .map(|server| {
                    let network = network.as_ref().ok_or(Failure::Network)?;
                    let answer = source::ask(network, &client, server);
                    println!("Ora da {server}: {answer:?}");
                    answer
                })
                .collect();
            // Se il servizio non attende più, il risultato non serve.
            let _ = sender.send(choose(&answers));
            let _ = done.signal();
        });
        Ok(Work {
            servers: self.servers.clone(),
            end,
            result,
        })
    }

    /// Consegna l'esito dell'ultimo tentativo, se è finito.
    fn finish_work(&mut self) {
        let result = match self.work.as_ref().map(|work| work.result.try_recv()) {
            None | Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(result)) => result,
            Some(Err(TryRecvError::Disconnected)) => Err(Failure::Network),
        };
        let work = self.work.take();
        if work.is_none_or(|work| work.servers != self.servers) {
            // Nel frattempo i server sono cambiati.
            return;
        }
        let request = match result {
            Ok(offset) => ClockRequest::Propose(offset),
            Err(failure) => ClockRequest::Report(failure),
        };
        let answer = self
            .clock
            .as_ref()
            .map(|(clock, _)| clock.perform(&request, TIMEOUT));
        if !matches!(answer, Some(Ok(()) | Err(ClockError::Refused(_)))) {
            self.clock = None;
        }
        let is_done = result.is_ok() && matches!(answer, Some(Ok(())));
        self.schedule.finish(nova_rt::now(), is_done);
    }
}

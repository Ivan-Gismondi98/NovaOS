//! Tutte le connessioni del motore, e quale aprire.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use nova_engine_client::{Replies, Reply, Request};
use nova_tls::Client;

use crate::checks::{self, Checks};
use crate::connection::{Connection, End, Learned, Stage};
use crate::keys::Known;
use crate::{Report, Server, System};

/// Connessioni insieme: il limite del servizio di rete per ogni programma è 32, e alcune servono per controllare i
/// certificati.
const MAX_OPEN: usize = 32 - checks::MAX_ASKED;
/// Nomi cercati insieme, per lo stesso motivo.
const MAX_RESOLVING: usize = 8;
/// Con lo stesso server, come negli altri browser.
const MAX_SAME: usize = 6;
/// Connessioni che il motore può avere chiesto. Le altre si rifiutano subito.
const MAX_ASKED: usize = 1024;
/// Una connessione su cui la risposta è finita da tanto lascia il posto a chi attende.
const IDLE: Duration = Duration::from_secs(3);
/// Una connessione chiesta prima che se ne aprisse un'altra che basta non serve più. Al motore si lascia il tempo di
/// cominciare a usare quella.
const USELESS: Duration = Duration::from_millis(200);
/// Lo stesso quando l'altra è solo libera, e il motore può averne bisogno di due.
const USELESS_IF_FREE: Duration = Duration::from_secs(10);
/// Ogni quanto rivedere chi attende il proprio turno.
const REVIEW: Duration = Duration::from_millis(500);
/// Ogni quanto riprovare a consegnare dati a un motore occupato.
const RETRY: Duration = Duration::from_millis(5);

/// HTTP/2, con cui una connessione basta per tutte le richieste a un server.
pub(crate) const MULTIPLEXED: &str = "h2";
const PLAIN: &str = "http/1.1";

pub(crate) struct Links<S: System, R> {
    system: S,
    /// Per chi può scegliere HTTP/2, e per chi no.
    clients: [Client; 2],
    learned: Learned<S>,
    replies: Replies,
    report: R,
    connections: BTreeMap<u32, Connection<S>>,
}

impl<S: System, R: FnMut(Report)> Links<S, R> {
    pub(crate) fn new(system: S, client: &Client, replies: Replies, report: R) -> Self {
        Self {
            system,
            clients: [
                client.with_protocols(&[MULTIPLEXED, PLAIN]),
                client.with_protocols(&[PLAIN]),
            ],
            learned: Learned {
                keys: Known::default(),
                certificates: Checks::new(client.clone()),
            },
            replies,
            report,
            connections: BTreeMap::new(),
        }
    }

    pub(crate) fn run(mut self, orders: &Receiver<(u32, Request)>, until: &AtomicU64) {
        loop {
            // Prima di leggere le richieste: quelle da interrompere sono già arrivate.
            let until = until.swap(0, Ordering::Acquire);
            loop {
                match orders.try_recv() {
                    Ok((number, request)) => self.receive(number, request),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            let stopped = self.connections.keys().copied();
            for number in stopped
                .filter(|number| u64::from(*number) < until)
                .collect::<Vec<_>>()
            {
                self.end(number, End::Stopped);
            }
            self.schedule();
            if !self.step() {
                self.wait();
            }
        }
    }

    fn receive(&mut self, number: u32, request: Request) {
        let result = match request {
            Request::Connect {
                host,
                port,
                is_encrypted,
                can_multiplex,
            } => return self.ask(number, host, port, is_encrypted, can_multiplex),
            Request::Close => {
                self.connections.remove(&number);
                return;
            }
            // Una connessione può essere finita mentre arrivava la richiesta.
            _ if !self.connections.contains_key(&number) => return,
            request => {
                let Some(connection) = self.connections.get_mut(&number) else {
                    return;
                };
                match request {
                    Request::Data(data) => connection.push(data),
                    Request::Read(count) => connection.grant(count),
                    _ => {
                        connection.finish();
                        Ok(())
                    }
                }
            }
        };
        if let Err(end) = result {
            self.end(number, end);
        }
    }

    fn ask(
        &mut self,
        number: u32,
        host: String,
        port: u16,
        is_encrypted: bool,
        can_multiplex: bool,
    ) {
        // Un numero ripetuto confonderebbe due connessioni.
        let is_repeated = self.connections.remove(&number).is_some();
        if is_repeated || port == 0 || host.is_empty() || self.connections.len() >= MAX_ASKED {
            self.replies.send(number, Reply::Broken);
            return;
        }
        let server = Server {
            host: host.to_lowercase(),
            port,
        };
        let connection = Connection::new(server, is_encrypted, can_multiplex);
        self.connections.insert(number, connection);
    }

    /// Chiude e avvisa: prima la finestra, poi il motore.
    fn end(&mut self, number: u32, end: End) {
        let Some(connection) = self.connections.remove(&number) else {
            return;
        };
        let reply = match end {
            End::Failed(reason) => {
                (self.report)(Report::Failed(connection.server, reason));
                Reply::Broken
            }
            End::Broken => Reply::Broken,
            End::Stopped => Reply::Stopped,
            End::Useless => Reply::Useless,
            End::Done => return,
        };
        self.replies.send(number, reply);
    }

    /// Avvia chi può cominciare, in ordine di arrivo.
    fn schedule(&mut self) {
        let queued = self.connections.iter();
        let queued: Vec<u32> = queued
            .filter(|(_, connection)| connection.is_queued())
            .map(|(number, _)| *number)
            .collect();
        for number in queued {
            match self.turn(number) {
                Turn::Wait => {}
                Turn::Useless => self.end(number, End::Useless),
                Turn::Now => {
                    let result = match self.connections.get_mut(&number) {
                        Some(connection) => connection.begin(&mut self.system),
                        None => Ok(()),
                    };
                    if let Err(end) = result {
                        self.end(number, end);
                    }
                }
            }
        }
    }

    /// Quanti nomi si cercano ora.
    fn resolving(&self) -> usize {
        let connections = self.connections.values();
        let resolving = connections
            .filter(|other| matches!(other.stage, Stage::Resolving(_) | Stage::FindingKeys(..)));
        resolving.count() + self.learned.certificates.resolving()
    }

    fn turn(&mut self, number: u32) -> Turn {
        let connection = &self.connections[&number];
        let mut same = 0;
        for other in self.connections.values() {
            if other.is_queued()
                || other.server != connection.server
                || other.is_encrypted != connection.is_encrypted
            {
                continue;
            }
            same += 1;
            // Il server può scegliere HTTP/2, e allora questa connessione basta: il motore la usa appena c'è.
            let is_undecided = connection.can_multiplex && other.can_multiplex && !other.is_open();
            // Se invece c'era già, il motore non può più usarla: il server ha chiesto di passare a un'altra.
            let is_enough =
                connection.can_multiplex && other.is_multiplexed && other.since > connection.since;
            let (last, was_received) = other.last;
            let is_free =
                other.is_open() && was_received && last > connection.since && last.elapsed() > IDLE;
            if is_undecided {
                return Turn::Wait;
            }
            if is_enough || is_free {
                let age = connection.since.elapsed().min(other.since.elapsed());
                let limit = if is_enough { USELESS } else { USELESS_IF_FREE };
                return if age > limit {
                    Turn::Useless
                } else {
                    Turn::Wait
                };
            }
        }
        if same >= MAX_SAME {
            return Turn::Wait;
        }
        if self.resolving() >= MAX_RESOLVING {
            return Turn::Wait;
        }
        let connections = self.connections.iter();
        let open = connections.filter(|(_, other)| !other.is_queued());
        if open.clone().count() < MAX_OPEN {
            return Turn::Now;
        }
        // La libera da più tempo, ma non un canale che il sito tiene aperto apposta.
        let idle = open
            .filter(|(_, other)| {
                let (last, was_received) = other.last;
                other.is_open()
                    && was_received
                    && last.elapsed() > IDLE
                    && (other.can_multiplex || !other.is_encrypted)
            })
            .min_by_key(|(_, other)| other.last.0)
            .map(|(number, _)| *number);
        match idle {
            Some(idle) => {
                self.end(idle, End::Broken);
                Turn::Now
            }
            None => Turn::Wait,
        }
    }

    /// Porta avanti tutte. Falso se non resta che attendere.
    fn step(&mut self) -> bool {
        let room = MAX_RESOLVING.saturating_sub(self.resolving());
        let certificates = &mut self.learned.certificates;
        let mut has_moved = certificates.step(&mut self.system, room);
        let mut ended = Vec::new();
        let [multiplexed, plain] = &self.clients;
        for (number, connection) in &mut self.connections {
            if connection.is_doubtful()
                && let Err(reason) = self.system.check()
            {
                ended.push((*number, reason.into()));
                continue;
            }
            let report = &mut self.report;
            let replies = &self.replies;
            let result = connection.step(
                &mut self.system,
                &mut self.learned,
                |host, can_multiplex, hidden| {
                    let client = if can_multiplex { multiplexed } else { plain };
                    match hidden {
                        Some(hidden) => client.hiding(hidden)?.session(host),
                        None => client.session(host),
                    }
                },
                |connection| {
                    if connection.is_encrypted {
                        report(Report::Verified(connection.server.clone()));
                    }
                    let is_multiplexed = connection.is_multiplexed;
                    replies.send(*number, Reply::Connected { is_multiplexed });
                },
                *number,
                replies,
            );
            match result {
                Ok(moved) => has_moved |= moved,
                Err(end) => ended.push((*number, end)),
            }
        }
        has_moved |= !ended.is_empty();
        for (number, end) in ended {
            self.end(number, end);
        }
        has_moved
    }

    fn wait(&mut self) {
        let mut lookups = Vec::new();
        let mut channels = Vec::new();
        let mut timeout: Option<Duration> = None;
        let mut limit = |new: Duration| timeout = Some(timeout.map_or(new, |old| old.min(new)));
        let now = Instant::now();
        let certificates = &self.learned.certificates;
        if let Some(end) = certificates.wait(&mut lookups, &mut channels) {
            limit(end.saturating_duration_since(now));
        }
        for connection in self.connections.values() {
            if let Some(end) = connection.deadline() {
                limit(end.saturating_duration_since(now));
            }
            match &connection.stage {
                Stage::Queued => limit(REVIEW),
                Stage::Resolving(lookup) | Stage::FindingKeys(lookup, _) => lookups.push(lookup),
                Stage::Connecting(channel, _)
                | Stage::Securing(channel, _)
                | Stage::Checking(channel, _) => {
                    channels.push(channel);
                }
                Stage::Open(channel, _) => {
                    if connection.is_held(&self.replies) {
                        limit(RETRY);
                    }
                    channels.push(channel);
                }
            }
        }
        self.system.wait(&lookups, &channels, timeout);
    }
}

enum Turn {
    Wait,
    Now,
    Useless,
}

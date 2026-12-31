//! Una connessione, da quando il motore la chiede a quando una delle due parti la chiude.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::mem;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use nova_engine_client::{MAX_PART, Replies, Reply, WINDOW};
use nova_tls::{HiddenName, Refusal, Rejection, Session};

use crate::checks::{Checks, PATIENCE, Verdict};
use crate::keys::Known;
use crate::{Reason, Server, System, is_public};

/// Il servizio di rete interroga fino a tre traduttori, per dieci secondi ciascuno.
const LOOKUP: Duration = Duration::from_secs(35);
/// Attesa di un server, e di uno che ha anche altri indirizzi.
const ANSWER: Duration = Duration::from_secs(20);
const ANSWER_WITH_OTHERS: Duration = Duration::from_secs(5);
/// Attesa della cifratura.
const SECURING: Duration = Duration::from_secs(20);
/// Una connessione già aperta non dice se il cavo è stato staccato: dopo questo silenzio si guarda la rete.
const SILENCE: Duration = Duration::from_secs(2);

pub(crate) enum Stage<S: System> {
    /// Attende il proprio turno.
    Queued,
    Resolving(S::Lookup),
    /// Cerca le chiavi per nascondere il nome, con gli indirizzi già trovati.
    FindingKeys(S::Lookup, VecDeque<IpAddr>),
    /// Con gli altri indirizzi da provare.
    Connecting(S::Channel, VecDeque<IpAddr>),
    Securing(S::Channel, Box<Session>),
    /// Il server è quello chiesto: resta da sapere se il suo certificato è stato revocato.
    Checking(S::Channel, Box<Session>),
    Open(S::Channel, Option<Box<Session>>),
}

pub(crate) struct Connection<S: System> {
    pub(crate) server: Server,
    pub(crate) is_encrypted: bool,
    pub(crate) can_multiplex: bool,
    pub(crate) is_multiplexed: bool,
    pub(crate) stage: Stage<S>,
    /// Le chiavi con cui nascondere il nome del sito, se ne pubblica.
    hidden: Option<HiddenName>,
    /// Il server ha già detto che quelle di prima erano vecchie: una seconda volta non gli si crede.
    has_new_keys: bool,
    /// L'ultimo indirizzo provato.
    address: Option<IpAddr>,
    /// Inizio di questa fase.
    pub(crate) since: Instant,
    /// Ultimo passaggio di dati, e se erano in arrivo.
    pub(crate) last: (Instant, bool),
    /// Ultima volta in cui si è guardata la rete, da quando il server non risponde.
    checked: Instant,
    /// Dati del motore non ancora partiti, e quanti byte del primo lo sono.
    outgoing: VecDeque<Vec<u8>>,
    start: usize,
    /// Byte del motore non ancora partiti, in tutto.
    waiting: u32,
    /// Byte che il motore può ancora ricevere.
    room: u32,
    /// Il motore non invierà altro, e il server lo sa.
    is_finishing: bool,
    has_finished: bool,
    /// Il server non invierà altro.
    has_ended: bool,
    /// La connessione si è interrotta: resta da consegnare ciò che era già arrivato.
    has_failed: bool,
}

/// Ciò che si è già chiesto dei siti, e che serve alle connessioni successive.
pub(crate) struct Learned<S: System> {
    pub(crate) keys: Known,
    pub(crate) certificates: Checks<S>,
}

/// Perché una connessione finisce.
pub(crate) enum End {
    /// Non si è mai aperta.
    Failed(Reason),
    /// Si è interrotta, o il motore non rispetta il protocollo.
    Broken,
    /// L'utente l'ha interrotta.
    Stopped,
    /// Non serve più: ce n'è un'altra.
    Useless,
    /// Entrambe le parti hanno finito.
    Done,
}

impl From<Reason> for End {
    fn from(reason: Reason) -> Self {
        Self::Failed(reason)
    }
}

/// Il motivo di un errore durante la cifratura.
fn reason(error: &io::Error) -> Reason {
    Refusal::of(error).map_or(Reason::Closed, Reason::Unsafe)
}

fn is_waiting(error: &io::Error) -> bool {
    error.kind() == ErrorKind::WouldBlock
}

impl<S: System> Connection<S> {
    pub(crate) fn new(server: Server, is_encrypted: bool, can_multiplex: bool) -> Self {
        let now = Instant::now();
        Self {
            server,
            is_encrypted,
            can_multiplex,
            is_multiplexed: false,
            stage: Stage::Queued,
            hidden: None,
            has_new_keys: false,
            address: None,
            since: now,
            last: (now, false),
            checked: now,
            outgoing: VecDeque::new(),
            start: 0,
            waiting: 0,
            room: WINDOW,
            is_finishing: false,
            has_finished: false,
            has_ended: false,
            has_failed: false,
        }
    }

    pub(crate) fn is_queued(&self) -> bool {
        matches!(self.stage, Stage::Queued)
    }

    pub(crate) fn is_open(&self) -> bool {
        matches!(self.stage, Stage::Open(..))
    }

    fn enter(&mut self, stage: Stage<S>) {
        self.stage = stage;
        self.since = Instant::now();
    }

    /// Dati del motore. Più di quelli che può mandare sono un errore, e anche dopo la fine.
    pub(crate) fn push(&mut self, data: Vec<u8>) -> Result<(), End> {
        let waiting = self.waiting.saturating_add(data.len() as u32);
        // Prima della risposta il motore non può sapere con chi parla.
        if !self.is_open() || self.is_finishing || waiting > WINDOW {
            return Err(End::Broken);
        }
        self.waiting = waiting;
        if !data.is_empty() {
            self.outgoing.push_back(data);
        }
        Ok(())
    }

    /// Il motore ha letto questi byte.
    pub(crate) fn grant(&mut self, count: u32) -> Result<(), End> {
        let room = self.room.saturating_add(count);
        if room > WINDOW {
            return Err(End::Broken);
        }
        self.room = room;
        Ok(())
    }

    pub(crate) fn finish(&mut self) {
        self.is_finishing = true;
    }

    /// Comincia, quando è il suo turno.
    pub(crate) fn begin(&mut self, system: &mut S) -> Result<(), End> {
        // Un nome che è un indirizzo non si cerca.
        if let Ok(address) = self.server.host.parse::<IpAddr>() {
            return self.connect(system, VecDeque::from([address]), Reason::Silent);
        }
        // Per norma è questo computer, qualunque cosa ne dica la rete.
        let host = &self.server.host;
        if host == "localhost" || host.ends_with(".localhost") {
            return Err(Reason::Local.into());
        }
        let lookup = system.resolve(&self.server.host)?;
        self.enter(Stage::Resolving(lookup));
        Ok(())
    }

    /// Prova il primo indirizzo che si può usare. Se non ce ne sono, `last` dice perché.
    fn connect(
        &mut self,
        system: &mut S,
        mut addresses: VecDeque<IpAddr>,
        mut last: Reason,
    ) -> Result<(), End> {
        while let Some(address) = addresses.pop_front() {
            // Dopo la traduzione: un nome qualsiasi può indicare il router.
            if !is_public(address) {
                last = Reason::Local;
                continue;
            }
            match system.connect(SocketAddr::new(address, self.server.port)) {
                Ok(channel) => {
                    self.address = Some(address);
                    self.enter(Stage::Connecting(channel, addresses));
                    return Ok(());
                }
                Err(reason) => last = reason,
            }
        }
        Err(last.into())
    }

    /// Quando la fase in corso è durata troppo.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        let limit = match &self.stage {
            Stage::Queued => return None,
            Stage::Open(..) if self.last.1 && self.outgoing.is_empty() => return None,
            Stage::Open(..) => return Some(self.checked.max(self.last.0) + SILENCE),
            Stage::Resolving(_) | Stage::FindingKeys(..) => LOOKUP,
            Stage::Connecting(_, others) if others.is_empty() => ANSWER,
            Stage::Connecting(..) => ANSWER_WITH_OTHERS,
            Stage::Securing(..) => SECURING,
            Stage::Checking(..) => PATIENCE,
        };
        Some(self.since + limit)
    }

    /// Il server tace dopo che gli si è scritto. Vero di rado, finché dura.
    pub(crate) fn is_doubtful(&mut self) -> bool {
        let now = Instant::now();
        let is_doubtful = self.is_open() && self.deadline().is_some_and(|end| now >= end);
        if is_doubtful {
            self.checked = now;
        }
        is_doubtful
    }

    /// Fa tutto ciò che si può senza attendere. Vero se qualcosa è cambiato.
    pub(crate) fn step(
        &mut self,
        system: &mut S,
        learned: &mut Learned<S>,
        session: impl FnOnce(&str, bool, Option<&HiddenName>) -> io::Result<Session>,
        opened: impl FnOnce(&Self),
        number: u32,
        replies: &Replies,
    ) -> Result<bool, End> {
        let is_late = self.deadline().is_some_and(|end| Instant::now() >= end);
        match &mut self.stage {
            Stage::Queued => return Ok(false),
            Stage::Resolving(lookup) => match system.addresses(lookup) {
                Some(addresses) => {
                    let addresses = VecDeque::from(addresses?);
                    self.find_keys(system, &learned.keys, addresses)?;
                }
                None if is_late => return Err(Reason::Silent.into()),
                None => return Ok(false),
            },
            Stage::FindingKeys(lookup, addresses) => match system.keys(lookup) {
                // Senza sapere se il sito ha chiavi non ci si collega: chi blocca la domanda leggerebbe il nome.
                Some(keys) => {
                    self.hidden = HiddenName::read(&keys?);
                    let hidden = self.hidden.clone();
                    learned.keys.remember(&self.server.host, hidden);
                    let addresses = mem::take(addresses);
                    self.connect(system, addresses, Reason::Unknown)?;
                }
                None if is_late => return Err(Reason::Silent.into()),
                None => return Ok(false),
            },
            Stage::Connecting(channel, others) => {
                let reason = match system.is_open(channel) {
                    Ok(true) => {
                        return self.secure(session, opened);
                    }
                    Ok(false) if !is_late => return Ok(false),
                    Ok(false) => Reason::Silent,
                    Err(reason) => reason,
                };
                let others = mem::take(others);
                self.connect(system, others, reason)?;
            }
            Stage::Securing(channel, session) => {
                let has_moved = match session.exchange(channel) {
                    Ok(has_moved) => has_moved,
                    Err(error) => {
                        self.change_keys(system, &mut learned.keys, &error)?;
                        return Ok(true);
                    }
                };
                if session.is_ready() {
                    self.is_multiplexed = session.protocol() == Some(crate::links::MULTIPLEXED);
                    // La domanda parte subito. Se non serve attendere, il sito sa subito che l'accordo è finito.
                    let certificate = session.certificate();
                    let verdict =
                        certificate.map(|certificate| learned.certificates.ask(certificate));
                    if let Stage::Securing(channel, session) =
                        mem::replace(&mut self.stage, Stage::Queued)
                    {
                        self.enter(Stage::Checking(channel, session));
                    }
                    match verdict {
                        Some(Verdict::Revoked | Verdict::Pending) => {}
                        _ => self.open(opened),
                    }
                } else if is_late {
                    return Err(Reason::Silent.into());
                } else {
                    return Ok(has_moved);
                }
            }
            Stage::Checking(_, session) => {
                let certificate = session.certificate();
                match certificate.map(|certificate| learned.certificates.ask(certificate)) {
                    Some(Verdict::Revoked) => {
                        return Err(Reason::Unsafe(Refusal::Revoked).into());
                    }
                    Some(Verdict::Pending) if !is_late => return Ok(false),
                    _ => self.open(opened),
                }
            }
            Stage::Open(..) => return self.pass(system, number, replies),
        }
        Ok(true)
    }

    /// Prima di collegarsi a un sito cifrato chiede se pubblica chiavi per nasconderne il nome. Con un'altra porta le
    /// pubblicherebbe sotto un altro nome, che nessuno usa.
    fn find_keys(
        &mut self,
        system: &mut S,
        known: &Known,
        addresses: VecDeque<IpAddr>,
    ) -> Result<(), End> {
        if self.is_encrypted && self.server.port == 443 {
            match known.find(&self.server.host) {
                Some(hidden) => self.hidden = hidden,
                None if addresses.is_empty() => {}
                None => {
                    let lookup = system.find_keys(&self.server.host)?;
                    self.enter(Stage::FindingKeys(lookup, addresses));
                    return Ok(());
                }
            }
        }
        self.connect(system, addresses, Reason::Unknown)
    }

    /// Dopo un errore si ricollega, una volta sola, se chi ospita il sito ha dimostrato che le chiavi sono altre o che non
    /// nasconde più i nomi. Altrimenti la connessione finisce.
    fn change_keys(
        &mut self,
        system: &mut S,
        known: &mut Known,
        error: &io::Error,
    ) -> Result<(), End> {
        let failed = End::Failed(reason(error));
        let (Some(rejection), false, Some(address)) =
            (Rejection::of(error), self.has_new_keys, self.address)
        else {
            return Err(failed);
        };
        self.has_new_keys = true;
        self.hidden = match rejection {
            Rejection::Others(keys) => Some(keys),
            Rejection::Unsupported => None,
        };
        known.remember(&self.server.host, self.hidden.clone());
        self.connect(system, VecDeque::from([address]), Reason::Silent)
    }

    fn secure(
        &mut self,
        session: impl FnOnce(&str, bool, Option<&HiddenName>) -> io::Result<Session>,
        opened: impl FnOnce(&Self),
    ) -> Result<bool, End> {
        if !self.is_encrypted {
            self.open(opened);
            return Ok(true);
        }
        // Un nome che nessun certificato può contenere.
        let session = session(&self.server.host, self.can_multiplex, self.hidden.as_ref())
            .map_err(|_| End::Failed(Reason::Unknown))?;
        if let Stage::Connecting(channel, _) = mem::replace(&mut self.stage, Stage::Queued) {
            self.enter(Stage::Securing(channel, Box::new(session)));
        }
        Ok(true)
    }

    fn open(&mut self, opened: impl FnOnce(&Self)) {
        match mem::replace(&mut self.stage, Stage::Queued) {
            Stage::Connecting(channel, _) => self.enter(Stage::Open(channel, None)),
            Stage::Checking(channel, session) => self.enter(Stage::Open(channel, Some(session))),
            stage => self.stage = stage,
        }
        self.last = (self.since, true);
        opened(self);
    }

    /// Consegna i dati nelle due direzioni.
    fn pass(&mut self, system: &mut S, number: u32, replies: &Replies) -> Result<bool, End> {
        let Stage::Open(channel, session) = &mut self.stage else {
            return Ok(false);
        };
        let mut has_moved = false;
        if let Some(session) = session {
            self.has_failed |= session.exchange(channel).is_err();
        }
        let mut sent = 0;
        while !self.has_failed
            && let Some(data) = self.outgoing.front()
        {
            let rest = &data[self.start..];
            let result = match session {
                Some(session) => {
                    let result = session.write(rest);
                    self.has_failed |= session.exchange(channel).is_err();
                    result
                }
                None => channel.write(rest),
            };
            match result {
                Ok(0) => break,
                Ok(count) => {
                    sent += count as u32;
                    self.start += count;
                    if self.start == data.len() {
                        self.start = 0;
                        self.outgoing.pop_front();
                    }
                }
                Err(error) if is_waiting(&error) => break,
                Err(_) => self.has_failed = true,
            }
        }
        if sent > 0 {
            self.waiting -= sent;
            self.last = (Instant::now(), false);
            replies.send(number, Reply::Sent(sent));
            has_moved = true;
        }
        if !self.has_failed && self.is_finishing && !self.has_finished && self.outgoing.is_empty() {
            if let Some(session) = session {
                session.finish();
                // Se il server se ne è già andato non importa.
                let _ = session.exchange(channel);
            }
            if !session
                .as_ref()
                .is_some_and(|session| session.has_waiting())
            {
                system.finish(channel);
                self.has_finished = true;
            }
        }
        let mut buffer = Vec::new();
        let mut has_more = true;
        while !self.has_ended && self.room > 0 && replies.has_room() {
            if buffer.is_empty() {
                buffer.resize(MAX_PART, 0);
            }
            let most = MAX_PART.min(self.room as usize);
            let result = match session {
                Some(session) => {
                    self.has_failed |= session.exchange(channel).is_err();
                    match session.read(&mut buffer[..most]) {
                        Ok(Some(count)) => Ok(count),
                        Ok(None) => Err(ErrorKind::WouldBlock.into()),
                        Err(error) => Err(error),
                    }
                }
                None => channel.read(&mut buffer[..most]),
            };
            match result {
                Ok(0) => {
                    self.has_ended = true;
                    replies.send(number, Reply::Ended);
                }
                Ok(count) => {
                    self.room -= count as u32;
                    replies.send(number, Reply::Data(buffer[..count].to_vec()));
                }
                Err(error) => {
                    has_more = false;
                    self.has_failed |= !is_waiting(&error);
                    break;
                }
            }
            self.last = (Instant::now(), true);
            has_moved = true;
        }
        if self.has_failed && (self.has_ended || !has_more) {
            return Err(End::Broken);
        }
        if self.has_finished && self.has_ended {
            return Err(End::Done);
        }
        Ok(has_moved)
    }

    /// Ci sono dati che il motore non può ancora ricevere, o potrebbero esserci.
    pub(crate) fn is_held(&self, replies: &Replies) -> bool {
        let is_full = self.room > 0 && !replies.has_room();
        self.is_open() && !self.has_ended && (is_full || self.has_failed)
    }
}

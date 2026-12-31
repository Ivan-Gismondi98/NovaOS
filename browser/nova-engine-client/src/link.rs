//! Messaggi con il motore, che possono arrivare in qualsiasi forma e in qualsiasi momento.

use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use nova_engine_protocol::{Command, Event, Fault, Reply, Request, receive, send};

/// Comandi che attendono il motore. Se diventano di più, il motore è bloccato.
const MAX_COMMANDS: usize = 1024;
/// Messaggi arrivati e non ancora letti. Oltre, è il motore che attende.
const MAX_EVENTS: usize = 64;
/// Risorse che il motore può chiedere insieme.
const MAX_REQUESTS: usize = 512;

/// Parti di connessioni che possono attendere il motore: al massimo 2 MiB.
const MAX_REPLIES: usize = 32;

/// Con cui chi ha la rete risponde al motore, da un altro thread.
#[derive(Clone)]
pub struct Replies {
    commands: SyncSender<Command>,
    /// Risposte non ancora partite.
    waiting: Arc<AtomicUsize>,
}

impl Replies {
    /// Conviene mandare altri dati. Se no, il motore è occupato.
    #[must_use]
    pub fn has_room(&self) -> bool {
        self.waiting.load(Ordering::Relaxed) < MAX_REPLIES
    }

    /// Dice quanto suono è uscito. Falso se il motore è finito. Se il motore è occupato si tralascia: ne arriva subito un altro.
    pub fn heard(&self, sound: u32, count: u64) -> bool {
        let sent = self.commands.try_send(Command::Heard(sound, count));
        !matches!(sent, Err(TrySendError::Disconnected(_)))
    }

    /// Falso se il motore è finito. Attende se il motore è molto in ritardo.
    pub fn send(&self, connection: u32, reply: Reply) -> bool {
        self.waiting.fetch_add(1, Ordering::Relaxed);
        self.commands.send(Command::Link(connection, reply)).is_ok()
    }
}

/// Chi dà al motore ciò che c'è fuori da lui. Viene chiamato dal thread che legge i messaggi, e non deve attendere.
pub trait Outside: Send + 'static {
    /// Una richiesta sulle connessioni.
    fn link(&mut self, connection: u32, request: Request);

    /// Parte di un suono: vedere [`Event::Sound`]. Se nessuno la riproduce, il motore se ne accorge e prosegue.
    fn sound(&mut self, _sound: u32, _part: Vec<u8>) {}

    /// Vedere [`Event::Hush`].
    fn hush(&mut self, _sound: u32) {}
}

impl<F: FnMut(u32, Request) + Send + 'static> Outside for F {
    fn link(&mut self, connection: u32, request: Request) {
        self(connection, request);
    }
}

/// Per un motore che non deve avere connessioni: le rifiuta tutte.
pub fn no_network(replies: Replies) -> impl FnMut(u32, Request) + Send + 'static {
    move |connection, request| {
        if let Request::Connect { .. } = request {
            replies.send(connection, Reply::Broken);
        }
    }
}

/// Il motore non si può più usare.
#[derive(Debug)]
pub enum Broken {
    /// È finito.
    Ended,
    Stream(io::Error),
    /// Ha mandato un messaggio che non segue il protocollo.
    Format,
    /// Non risponde da troppo tempo.
    Silent,
}

impl From<Fault> for Broken {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Closed => Self::Ended,
            Fault::Stream(error) => Self::Stream(error),
            Fault::Format => Self::Format,
        }
    }
}

pub struct Link {
    commands: SyncSender<Command>,
    events: Receiver<Result<Event, Fault>>,
    /// Attesa più lunga di una risposta.
    limit: Duration,
    /// Numero dell'ultima domanda, e quando è partita se manca la risposta.
    question: u32,
    asked: Option<Instant>,
    /// Ultimo messaggio del motore.
    heard: Instant,
    /// Risorse chieste e non ancora arrivate.
    requests: HashSet<u32>,
}

impl Link {
    /// Con un motore che risponde entro `limit` anche mentre disegna. `arrived` viene chiamata, da un altro thread, dopo ogni
    /// messaggio e alla fine. `connect` riceve il modo di rispondere, e restituisce chi tratta connessioni e suoni: anche
    /// questo da un altro thread.
    pub fn new<N: Outside>(
        mut source: impl Read + Send + 'static,
        mut target: impl Write + Send + 'static,
        limit: Duration,
        arrived: impl Fn() + Send + 'static,
        connect: impl FnOnce(Replies) -> io::Result<N>,
    ) -> io::Result<Self> {
        let (commands, waiting) = sync_channel::<Command>(MAX_COMMANDS);
        let count = Arc::new(AtomicUsize::new(0));
        let mut outside = connect(Replies {
            commands: commands.clone(),
            waiting: Arc::clone(&count),
        })?;
        let (sender, events) = sync_channel(MAX_EVENTS);
        thread::Builder::new().spawn(move || {
            loop {
                let event = match receive(&mut source) {
                    Ok(Event::Link(connection, request)) => {
                        outside.link(connection, request);
                        continue;
                    }
                    Ok(Event::Sound(sound, part)) => {
                        outside.sound(sound, part);
                        continue;
                    }
                    Ok(Event::Hush(sound)) => {
                        outside.hush(sound);
                        continue;
                    }
                    event => event,
                };
                let is_last = event.is_err();
                let is_over = sender.send(event).is_err() || is_last;
                arrived();
                if is_over {
                    return;
                }
            }
        })?;
        thread::Builder::new().spawn(move || {
            for command in waiting {
                let is_reply = matches!(command, Command::Link(..));
                // Se il motore è finito, lo dice l'altro thread.
                if send(&command, &mut target).is_err() {
                    return;
                }
                if is_reply {
                    count.fetch_sub(1, Ordering::Relaxed);
                }
            }
        })?;
        Ok(Self {
            commands,
            events,
            limit,
            question: 0,
            asked: None,
            heard: Instant::now(),
            requests: HashSet::new(),
        })
    }

    /// Manda un comando, senza attendere. Una risposta a una risorsa che il motore non chiede più si tralascia.
    pub fn send(&mut self, command: Command) -> Result<(), Broken> {
        let is_wanted = match &command {
            Command::Respond { request, .. } | Command::Part(request, _) => {
                self.requests.contains(request)
            }
            Command::Complete(request) | Command::Refuse(request) | Command::Go(request) => {
                self.requests.remove(request)
            }
            _ => true,
        };
        if !is_wanted {
            return Ok(());
        }
        self.commands
            .try_send(command)
            .map_err(|error| match error {
                TrySendError::Full(_) => Broken::Silent,
                TrySendError::Disconnected(_) => Broken::Ended,
            })
    }

    /// Messaggio successivo. `None` se entro `timeout` non ne arrivano.
    pub fn next(&mut self, timeout: Duration) -> Result<Option<Event>, Broken> {
        let end = Instant::now() + timeout;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            // Si torna qui in tempo per una domanda, o per accorgersi che manca la risposta.
            let pause = self.limit / 4;
            match self.events.recv_timeout(left.min(pause)) {
                Ok(event) => {
                    self.heard = Instant::now();
                    if let Some(event) = self.check(event?)? {
                        return Ok(Some(event));
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return Err(Broken::Ended),
                Err(RecvTimeoutError::Timeout) => {
                    if self.asked.is_some_and(|asked| asked.elapsed() > self.limit) {
                        return Err(Broken::Silent);
                    }
                    if self.asked.is_none() && self.heard.elapsed() >= pause {
                        self.question = self.question.wrapping_add(1);
                        self.asked = Some(Instant::now());
                        self.send(Command::Ping(self.question))?;
                    }
                }
            }
            if Instant::now() >= end {
                return Ok(None);
            }
        }
    }

    /// Toglie i messaggi che servono solo qui, e rifiuta quelli validi ma fuori posto.
    fn check(&mut self, event: Event) -> Result<Option<Event>, Broken> {
        match event {
            Event::Alive(number) => {
                if self.asked.take().is_none() || number != self.question {
                    return Err(Broken::Format);
                }
                return Ok(None);
            }
            Event::Request { request, .. } | Event::Visit { request, .. }
                if self.requests.len() >= MAX_REQUESTS || !self.requests.insert(request) =>
            {
                return Err(Broken::Format);
            }
            // Può essersi incrociato con la fine della risposta.
            Event::Cancel(request) if !self.requests.remove(&request) => return Ok(None),
            _ => {}
        }
        Ok(Some(event))
    }
}

#[cfg(test)]
mod tests;

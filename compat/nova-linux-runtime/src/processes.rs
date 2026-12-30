//! Programmi avviati dal programma. Ognuno è un processo di NOVA OS, con le stesse cartelle.
//!
//! Linux crea un processo copiando quello attuale, poi la copia esegue un altro programma. Qui il secondo passo
//! è reale e il primo no: tra i due è lo stesso thread a fare la parte della copia, mentre l'originale attende.
//! Funziona perché chi usa `vfork`, come le librerie C per avviare un programma, chiede proprio questo.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::mem;
use core::time::Duration;

use nova_linux_abi::Errno;
use nova_linux_signals::{Ends, KILL, Link};
use nova_net_client::SERVICE;
use nova_program::startup::{Kind, send};
use nova_rt::ipc::{Channel, Event, Handle};
use nova_rt::process::{Launch, Outcome, Process, Program};
use nova_rt::{CallError, Rights};
use nova_terminal_client::{self as terminal, Terminal};

use crate::files::Files;

/// Numero di chi ha avviato il primo processo, che non è un programma per Linux.
pub(crate) const OUTSIDE: u64 = 1;
/// Processi avviati e non ancora attesi: se ne possono attendere 64 insieme.
const MAX_CHILDREN: usize = 60;
/// Il limite vero è quello di chi ha avviato l'applicazione.
const MAX_PAGES: u64 = u64::MAX;
/// Attesa massima perché il nuovo processo legga ognuno dei propri dati.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Aggiunto al numero del segnale nel codice di uscita: i codici di Linux arrivano a 255.
const SIGNAL_CODE: u32 = 256;
const ABORTED: u8 = 6;
const KILLED: u8 = 9;

/// Come è finito un processo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Code(u8),
    Signal(u8),
    /// Non è finito: un segnale lo ha sospeso.
    Stopped(u8),
    /// Riprende dopo una sospensione.
    Resumed,
}

impl Status {
    /// Codice di uscita del processo di NOVA OS.
    pub(crate) fn code(self) -> u32 {
        match self {
            Self::Code(code) => code.into(),
            Self::Signal(signal) => SIGNAL_CODE + u32::from(signal),
            Self::Stopped(_) | Self::Resumed => SIGNAL_CODE + u32::from(ABORTED),
        }
    }

    fn from_outcome(outcome: Outcome) -> Self {
        /// Segnale per le eccezioni del processore: divisione, passo singolo, istruzione errata.
        const EXCEPTIONS: [(u8, u8); 4] = [(0, 8), (1, 5), (3, 5), (6, 4)];
        const BAD_ACCESS: u8 = 11;
        match outcome {
            Outcome::Exited(code) => match u8::try_from(code) {
                Ok(code) => Self::Code(code),
                Err(_) => match code.checked_sub(SIGNAL_CODE) {
                    Some(signal @ 1..=64) => Self::Signal(signal as u8),
                    // Il traduttore si è interrotto.
                    _ => Self::Signal(ABORTED),
                },
            },
            Outcome::Failed(exception) => {
                let found = EXCEPTIONS.iter().find(|(number, _)| *number == exception);
                Self::Signal(found.map_or(BAD_ACCESS, |(_, signal)| *signal))
            }
            Outcome::Stopped => Self::Signal(KILLED),
        }
    }

    /// Valore scritto da `wait4`.
    fn encode(self) -> u32 {
        match self {
            Self::Code(code) => u32::from(code) << 8,
            Self::Signal(signal) => signal.into(),
            Self::Stopped(signal) => u32::from(signal) << 8 | 0x7f,
            Self::Resumed => 0xffff,
        }
    }
}

enum State {
    Running {
        process: Process,
        link: Box<Link>,
        /// Segnale con cui è stato fermato.
        signal: Option<u8>,
        /// Ultimo valore di `Link::stopped`, e novità che nessuno ha ancora atteso.
        state: u32,
        change: Option<Status>,
    },
    Ended(Status),
}

/// Che cosa esegue un nuovo processo.
pub(crate) enum Content<'a> {
    Program {
        arguments: &'a [Vec<u8>],
        variables: &'a [Vec<u8>],
    },
    /// Attende la scelta di un file, vedere [`crate::dialogs`].
    Dialog {
        arguments: &'a [Vec<u8>],
        chooser: Channel,
    },
    /// Prosegue questo programma, nello stato indicato.
    Copy(&'a [u8]),
}

pub(crate) enum Check {
    /// Numero ed esito, nel formato di `wait4`.
    Ended(u64, u32),
    /// Tutti ancora attivi: gli oggetti da attendere.
    Running(Vec<Handle>),
}

pub(crate) struct Processes {
    /// Numero di questo processo e di chi lo ha avviato.
    pub(crate) number: u64,
    pub(crate) parent: u64,
    children: Vec<(u64, State)>,
    next: u64,
    /// Percorso del traduttore, da eseguire in ogni nuovo processo.
    path: Vec<u8>,
    translator: Option<Program>,
    terminal: Option<Rc<Terminal>>,
    /// Segnalato quando un altro processo invia un segnale a questo.
    inbox: Option<Rc<Event>>,
    /// Collegamento con chi ha avviato questo processo.
    pub(crate) up: Option<Link>,
    /// Segnali ignorati e bloccati all'inizio.
    pub(crate) sets: [u64; 2],
    /// Processi finiti di cui il programma non è ancora stato avvisato.
    pub(crate) finished: Vec<(u64, Status)>,
    /// Segnali inviati da processi intanto finiti.
    last: Vec<(u64, u64)>,
}

impl Processes {
    pub(crate) fn new(
        number: u64,
        parent: u64,
        path: Vec<u8>,
        terminal: Option<Rc<Terminal>>,
    ) -> Self {
        Self {
            number,
            parent,
            children: Vec::new(),
            next: number + 1,
            path,
            translator: None,
            terminal,
            inbox: None,
            up: None,
            sets: [0; 2],
            finished: Vec::new(),
            last: Vec::new(),
        }
    }

    pub(crate) fn connect(&mut self, (link, inbox, sets): (Link, Event, [u64; 2])) {
        self.up = Some(link);
        self.inbox = Some(Rc::new(inbox));
        self.sets = sets;
    }

    pub(crate) fn terminal(&self) -> Option<&Terminal> {
        self.terminal.as_deref()
    }

    pub(crate) fn inbox(&mut self) -> Result<Rc<Event>, Errno> {
        if self.inbox.is_none() {
            let event = Event::new().map_err(|_| Errno::NoMemory)?;
            self.inbox = Some(Rc::new(event));
        }
        self.inbox.clone().ok_or(Errno::NoMemory)
    }

    /// Numero per un nuovo processo.
    pub(crate) fn reserve(&mut self) -> Result<u64, Errno> {
        if self.children.len() >= MAX_CHILDREN {
            return Err(Errno::TryAgain);
        }
        match &self.terminal {
            Some(terminal) => terminal.reserve(self.number).map_err(convert),
            None => self.new_number(),
        }
    }

    /// Numero mai usato, anche per un thread. Con un terminale non lo ha nessun altro processo.
    pub(crate) fn new_number(&mut self) -> Result<u64, Errno> {
        if let Some(terminal) = &self.terminal {
            return terminal.unique_number().map_err(convert);
        }
        let number = self.next;
        self.next += 1;
        Ok(number)
    }

    /// Un processo finito senza mai partire davvero.
    pub(crate) fn add_ended(&mut self, number: u64, status: Status) {
        if let Some(terminal) = &self.terminal {
            // Senza terminale non c'è nulla da togliere.
            let _ = terminal.remove(number);
        }
        self.children.push((number, State::Ended(status)));
        self.finished.push((number, status));
    }

    /// Avvia un processo. Un nuovo programma dev'essere già stato controllato da `load::examine`. Gli ultimi
    /// argomenti sono gli insiemi di segnali che ignora e blocca.
    pub(crate) fn start(
        &mut self,
        number: u64,
        path: &[u8],
        content: Content<'_>,
        files: &mut Files,
        [ignored, blocked]: [u64; 2],
    ) -> Result<(), Errno> {
        let inbox = self.inbox()?;
        if self.translator.is_none() {
            let content = files.read_whole(&self.path)?;
            let program = Program::from_file(&content).map_err(|_| Errno::NoMemory)?;
            self.translator = Some(program);
        }
        let translator = self.translator.as_ref().ok_or(Errno::NoMemory)?;
        let is_copy = matches!(content, Content::Copy(_));
        let created = Link::new(&inbox, ignored, blocked);
        let (link, ends, others) = created.map_err(|_| Errno::NoMemory)?;
        let (process, channel) = start(translator, [number, self.number], is_copy)?;
        let added = match &self.terminal {
            Some(terminal) => terminal.add(number, others, &process).map_err(convert),
            None => Ok(()),
        };
        let result = added.and_then(|()| {
            let terminal = self.terminal.as_deref();
            give(&channel, &self.path, path, content, files, ends, terminal)
        });
        if let Err(error) = result {
            let _ = process.stop();
            return Err(error);
        }
        let state = State::Running {
            process,
            link: Box::new(link),
            signal: None,
            state: 0,
            change: None,
        };
        self.children.push((number, state));
        Ok(())
    }

    /// Cerca i processi sospesi o ripresi. Vero se ce ne sono di nuovi.
    pub(crate) fn update_stopped(&mut self) -> bool {
        let mut is_changed = false;
        for (number, state) in &mut self.children {
            if let State::Running {
                link,
                state,
                change,
                ..
            } = state
            {
                let (now, signal) = link.stopped();
                if now != *state {
                    *state = now;
                    let status = signal.map_or(Status::Resumed, Status::Stopped);
                    *change = Some(status);
                    self.finished.push((*number, status));
                    is_changed = true;
                }
            }
        }
        is_changed
    }

    /// Cerca i processi appena finiti.
    pub(crate) fn update(&mut self) {
        for (number, state) in &mut self.children {
            if let State::Running {
                process,
                link,
                signal,
                ..
            } = state
                && let Ok(Some(outcome)) = process.outcome()
            {
                let signal = signal.or(link.ended_by());
                let status = match (outcome, signal) {
                    (Outcome::Stopped, Some(signal)) => Status::Signal(signal),
                    _ => Status::from_outcome(outcome),
                };
                // Può averne inviati subito prima di finire.
                self.last.push((*number, link.take()));
                *state = State::Ended(status);
                self.finished.push((*number, status));
            }
        }
    }

    /// Cerca un processo finito, quello indicato o uno qualsiasi, e lo dimentica. `accepts` indica quali novità contano
    /// tra quelle di un processo ancora attivo.
    pub(crate) fn check(
        &mut self,
        wanted: Option<u64>,
        accepts: impl Fn(Status) -> bool,
    ) -> Result<Check, Errno> {
        let matches = |number: u64| wanted.is_none_or(|wanted| wanted == number);
        self.update();
        self.update_stopped();
        let mut running = Vec::new();
        for (index, (number, state)) in self.children.iter_mut().enumerate() {
            match state {
                _ if !matches(*number) => {}
                State::Running { change, .. } if change.is_some_and(&accepts) => {
                    let status = change.take().map_or(0, Status::encode);
                    return Ok(Check::Ended(*number, status));
                }
                State::Running { process, .. } => running.push(&*process),
                State::Ended(status) => {
                    let result = Check::Ended(*number, status.encode());
                    self.children.remove(index);
                    return Ok(result);
                }
            }
        }
        if running.is_empty() {
            return Err(Errno::NoChild);
        }
        copies(running.into_iter()).map(Check::Running)
    }

    /// Ciò che avvisa di un segnale: l'evento di questo processo e, se `ends` è vero, la fine di quelli che ha
    /// avviato. Va chiamata dopo [`Self::update`].
    pub(crate) fn watch(&mut self, ends: bool) -> Result<(Rc<Event>, Vec<Handle>), Errno> {
        let inbox = self.inbox()?;
        let running = self.children.iter().filter_map(|(_, state)| match state {
            State::Running { process, .. } if ends => Some(process),
            _ => None,
        });
        Ok((inbox, copies(running)?))
    }

    /// Segnali arrivati da ogni altro processo, come insiemi.
    pub(crate) fn receive(&mut self) -> Vec<(u64, u64)> {
        let mut arrived = mem::take(&mut self.last);
        if let Some(link) = &mut self.up {
            arrived.push((self.parent, link.take()));
        }
        for (number, state) in &mut self.children {
            if let State::Running { link, .. } = state {
                arrived.push((*number, link.take()));
            }
        }
        arrived.retain(|(_, signals)| *signals != 0);
        arrived
    }

    /// Invia un segnale a un processo avviato da questo o a chi lo ha avviato. Con zero controlla solo che esista.
    pub(crate) fn send(&mut self, number: u64, signal: u64) -> Result<(), Errno> {
        if number == self.parent
            && let Some(link) = &self.up
        {
            if signal != 0 {
                link.send(signal);
            }
            return Ok(());
        }
        let child = self.children.iter_mut().find(|child| child.0 == number);
        let (_, state) = child.ok_or(Errno::Search)?;
        deliver(state, signal)
    }

    /// Invia un segnale a tutti i processi avviati da questo.
    pub(crate) fn send_to_all(&mut self, signal: u64) -> Result<(), Errno> {
        self.children
            .iter_mut()
            .try_for_each(|(_, state)| deliver(state, signal))
    }
}

fn convert(error: terminal::Error) -> Errno {
    match error {
        terminal::Error::NotFound => Errno::Search,
        terminal::Error::Refused => Errno::TryAgain,
        terminal::Error::Closed => Errno::Io,
    }
}

fn deliver(state: &mut State, signal: u64) -> Result<(), Errno> {
    if let State::Running {
        process,
        link,
        signal: sent,
        ..
    } = state
        && signal != 0
    {
        // Vale anche se il programma non chiama più il sistema.
        if signal == KILL || link.is_fatal(signal) {
            process.stop().map_err(|_| Errno::Io)?;
            sent.get_or_insert(signal as u8);
        } else {
            link.send(signal);
        }
    }
    Ok(())
}

/// Un altro thread può dimenticare un processo mentre questo lo attende.
fn copies<'a>(processes: impl Iterator<Item = &'a Process>) -> Result<Vec<Handle>, Errno> {
    let copies = processes.map(|process| process.0.duplicate(Rights::WAIT));
    copies
        .collect::<Result<_, _>>()
        .map_err(|_| Errno::NoMemory)
}

fn start(
    translator: &Program,
    arguments: [u64; 2],
    is_copy: bool,
) -> Result<(Process, Channel), Errno> {
    let [near, far] = Channel::pair().map_err(|_| Errno::NoMemory)?;
    let launch = Launch {
        // Come su Linux, i processi di un'applicazione si dividono la memoria man mano che la usano.
        pages: MAX_PAGES,
        share_pages: true,
        arguments,
        can_place: true,
        copy_placed: is_copy,
        ..Launch::ORDINARY
    };
    match translator.start_with(&launch, Some(far.0)) {
        Ok(process) => Ok((process, near)),
        Err(CallError::Memory) => Err(Errno::NoMemory),
        Err(CallError::Limit) => Err(Errno::TryAgain),
        Err(_) => Err(Errno::Io),
    }
}

/// Consegna al nuovo processo tutto ciò che deve avere.
fn give(
    channel: &Channel,
    translator: &[u8],
    path: &[u8],
    content: Content<'_>,
    files: &mut Files,
    signals: Ends,
    terminal: Option<&Terminal>,
) -> Result<(), Errno> {
    let send = |kind, data: &[u8], handle| {
        send(channel, kind, data, handle, TIMEOUT).map_err(|_| Errno::Io)
    };
    let is_copy = matches!(content, Content::Copy(_));
    for argument in [translator, path] {
        send(Kind::Argument, argument, None)?;
    }
    match content {
        Content::Program {
            arguments,
            variables,
        } => {
            for argument in arguments {
                send(Kind::Argument, argument, None)?;
            }
            for variable in variables {
                send(Kind::Variable, variable, None)?;
            }
        }
        Content::Dialog { arguments, chooser } => {
            for argument in arguments {
                send(Kind::Argument, argument, None)?;
            }
            let name = nova_file_choice::SERVICE.as_bytes();
            send(Kind::Service, name, Some(chooser.0))?;
        }
        Content::Copy(state) => send(Kind::State, state, None)?,
    }
    for (name, folder) in files.share()? {
        send(Kind::Folder, &name, Some(folder.0))?;
    }
    if let Some(network) = files.share_network() {
        send(Kind::Service, SERVICE.as_bytes(), Some(network.0.0))?;
    }
    if let Some(audio) = files.share_audio() {
        send(
            Kind::Service,
            nova_audio_client::SERVICE.as_bytes(),
            Some(audio.0.0),
        )?;
    }
    if let Some(terminal) = terminal {
        let channel = terminal.share().map_err(convert)?;
        send(Kind::Service, terminal::SERVICE.as_bytes(), Some(channel.0))?;
    }
    for handle in signals {
        send(Kind::Signals, b"", Some(handle))?;
    }
    send(Kind::Directory, &files.paths.current, None)?;
    for file in files.inheritance(is_copy)? {
        let mut handles = file.handles.into_iter();
        send(Kind::File, &file.data, handles.next())?;
        for handle in handles {
            send(Kind::File, b"", Some(handle))?;
        }
    }
    send(Kind::End, b"", None)
}

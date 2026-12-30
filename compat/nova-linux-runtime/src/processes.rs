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
use nova_rt::pipe::{Reader, Writer};
use nova_rt::process::{Launch, Outcome, Process, Program};
use nova_rt::{CallError, Rights};
use nova_terminal_client::{self as terminal, Terminal};

use crate::consoles;
use crate::files::Files;

/// Numero di chi ha avviato il primo processo, che non è un programma per Linux.
pub(crate) const OUTSIDE: u64 = 1;
/// Processi avviati e non ancora attesi: se ne possono attendere 64 insieme.
const MAX_CHILDREN: usize = 60;
/// Servizio con cui un processo riceve il programma da eseguire in quelli che avvierà.
pub(crate) const TRANSLATOR: &str = "traduttore";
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
        /// Non può inviare segnali a questo.
        is_isolated: bool,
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

/// Ciò a cui un nuovo processo rinuncia dall'inizio.
#[derive(Clone, Copy)]
pub(crate) struct Isolation {
    /// Non vede chi lo ha avviato, e non ne riceve il terminale.
    pub(crate) is_isolated: bool,
    pub(crate) has_network: bool,
}

/// Ciò che chi avvia un processo gli dice insieme al suo numero.
#[derive(Clone, Copy, Default)]
pub(crate) struct Birth {
    pub(crate) number: u64,
    /// Quanti numeri può usare, a partire dal proprio. Zero se li può scegliere, come chi non è isolato.
    pub(crate) room: u64,
    /// Vedere `Files::sends_content`.
    pub(crate) sends_content: bool,
    /// Chi lo avvia ha già rinunciato alle cartelle, quindi vi rinuncia anche lui.
    pub(crate) is_detached: bool,
}

impl Birth {
    const CONTENT: u64 = 1 << 40;
    const DETACHED: u64 = 1 << 41;

    fn encode(self) -> u64 {
        let size = self.room.checked_ilog2().unwrap_or(0);
        let content = if self.sends_content { Self::CONTENT } else { 0 };
        let detached = if self.is_detached { Self::DETACHED } else { 0 };
        self.number | u64::from(size) << 32 | content | detached
    }

    pub(crate) fn decode(word: u64) -> Self {
        let size = word >> 32 & 0x3f;
        Self {
            number: word & 0xffff_ffff,
            room: if size == 0 { 0 } else { 1 << size },
            sends_content: word & Self::CONTENT != 0,
            is_detached: word & Self::DETACHED != 0,
        }
    }
}

/// Numeri per il primo processo isolato, e parti in cui ognuno divide i propri: una per i thread, le altre per i
/// processi che avvia. Con meno di [`FEWEST`] ha solo thread.
const FIRST_ROOM: u64 = 1 << 24;
const PARTS: u64 = 1 << 7;
const FEWEST: u64 = 1 << 10;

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
    /// Vedere [`Birth::room`].
    room: u64,
    /// Processi isolati avviati finora.
    isolated: u64,
    /// Percorso del traduttore, da eseguire in ogni nuovo processo.
    path: Vec<u8>,
    /// In comune con chi ha avviato questo processo: ogni copia occuperebbe memoria del kernel.
    pub(crate) translator: Option<Program>,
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
            room: 0,
            isolated: 0,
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

    pub(crate) fn set_room(&mut self, room: u64) {
        self.room = room;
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

    /// Quanti numeri riceve ogni processo isolato avviato da questo.
    fn room_for_child(&self) -> u64 {
        match self.room {
            0 => FIRST_ROOM,
            1..=FEWEST => 0,
            room => room / PARTS,
        }
    }

    /// Numero per un nuovo processo.
    pub(crate) fn reserve(&mut self, is_isolated: bool) -> Result<u64, Errno> {
        if self.children.len() >= MAX_CHILDREN {
            return Err(Errno::TryAgain);
        }
        if is_isolated {
            // Nessuno di loro può chiedere un numero a chi li distingue tutti, quindi ognuno ne ha una parte sua.
            let room = self.room_for_child();
            let start = if self.room == 0 { 0 } else { self.number };
            for _ in 1..PARTS {
                let number = start + room * (1 + self.isolated % (PARTS - 1));
                self.isolated += 1;
                if room != 0 && self.children.iter().all(|child| child.0 != number) {
                    return Ok(number);
                }
            }
            return Err(Errno::TryAgain);
        }
        match &self.terminal {
            Some(terminal) => terminal.reserve(self.number).map_err(convert),
            None => self.new_number(|_| false),
        }
    }

    /// Dimentica un numero di [`Self::reserve`] con cui non è partito nulla.
    pub(crate) fn forget(&mut self, number: u64) {
        if let Some(terminal) = &self.terminal {
            // Senza terminale non c'è nulla da togliere.
            let _ = terminal.remove(number);
        }
    }

    /// Numero mai usato, anche per un thread. Con un terminale non lo ha nessun altro processo. `is_used` serve a chi ne
    /// ha pochi, che col tempo ripete quelli dei thread finiti.
    pub(crate) fn new_number(&mut self, is_used: impl Fn(u64) -> bool) -> Result<u64, Errno> {
        if self.room != 0 {
            let room = if self.room <= FEWEST {
                self.room
            } else {
                self.room / PARTS
            };
            for _ in 1..room {
                let number = self.next;
                self.next += 1;
                if self.next >= self.number + room {
                    self.next = self.number + 1;
                }
                if !is_used(number) {
                    return Ok(number);
                }
            }
            return Err(Errno::TryAgain);
        }
        if let Some(terminal) = &self.terminal {
            return terminal.unique_number().map_err(convert);
        }
        let number = self.next;
        self.next += 1;
        Ok(number)
    }

    /// Un processo finito senza mai partire davvero.
    pub(crate) fn add_ended(&mut self, number: u64, status: Status) {
        self.forget(number);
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
        isolation: Isolation,
    ) -> Result<(), Errno> {
        let Isolation {
            is_isolated,
            has_network,
        } = isolation;
        let birth = Birth {
            number,
            room: if is_isolated {
                self.room_for_child()
            } else {
                0
            },
            sends_content: files.sends_content,
            is_detached: files.is_detached(),
        };
        let inbox = self.inbox()?;
        let translator = translator(&mut self.translator, &self.path, files)?;
        let is_copy = matches!(content, Content::Copy(_));
        let created = Link::new(&inbox, ignored, blocked);
        let (link, ends, others) = created.map_err(|_| Errno::NoMemory)?;
        let (process, channel) = start(translator, [birth.encode(), self.number], is_copy)?;
        let terminal = self.terminal.as_deref().filter(|_| !is_isolated);
        // Una copia che trova aperto un terminale nuovo sta per usarlo al posto di quello di questo processo.
        let console = (is_copy && !is_isolated)
            .then(|| files.free_console())
            .flatten();
        let added = match (&console, terminal) {
            (Some((_, console)), _) => {
                if let Some(terminal) = terminal {
                    let _ = terminal.remove(number);
                }
                let member = console.reserve(self.number).map_err(convert);
                member.and_then(|member| {
                    let added = console.add(member, others, &process);
                    added.map(|()| Some(member)).map_err(convert)
                })
            }
            (None, Some(terminal)) => {
                let added = terminal.add(number, others, &process);
                added.map(|()| None).map_err(convert)
            }
            (None, None) => Ok(None),
        };
        let result = added.and_then(|member| {
            let member = console
                .zip(member)
                .map(|((path, _), member)| (path, member));
            let files = (files, member);
            let translator = (&self.path[..], translator);
            let services = (terminal, has_network);
            give(&channel, translator, path, content, files, ends, services)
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
            is_isolated,
        };
        self.children.push((number, state));
        Ok(())
    }

    /// Avvia il processo che segue un nuovo terminale, vedere [`consoles`]. Non è tra quelli che il programma conosce.
    pub(crate) fn start_console(
        &mut self,
        files: &mut Files,
        streams: (Reader, Writer),
        terminal: Channel,
    ) -> Result<(), Errno> {
        let translator = translator(&mut self.translator, &self.path, files)?;
        let (process, channel) = start(translator, [0; 2], false)?;
        let service = consoles::SERVICE.as_bytes();
        let parts = [
            (Kind::Input, &b""[..], Some(streams.0.0)),
            (Kind::Output, b"", Some(streams.1.0)),
            (Kind::Service, service, Some(terminal.0)),
            (Kind::End, b"", None),
        ];
        let mut parts = parts.into_iter();
        let result =
            parts.try_for_each(|(kind, data, handle)| send(&channel, kind, data, handle, TIMEOUT));
        result.map_err(|_| {
            let _ = process.stop();
            Errno::Io
        })
    }

    /// Da ora questo processo appartiene a un altro terminale, in cui ha un altro numero.
    pub(crate) fn adopt(&mut self, terminal: Rc<Terminal>, number: u64) {
        self.terminal = Some(terminal);
        self.number = number;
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
                is_isolated,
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
                if !*is_isolated {
                    self.last.push((*number, link.take()));
                }
                *state = State::Ended(status);
                self.finished.push((*number, status));
            }
        }
    }

    /// Cerca un processo finito, quello indicato o uno qualsiasi, e lo dimentica. `accepts` indica quali novità contano
    /// tra quelle di un processo ancora attivo. Uno finito vale solo con `ended`, e con `keeps` non si dimentica nulla.
    pub(crate) fn check(
        &mut self,
        wanted: Option<u64>,
        ended: bool,
        keeps: bool,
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
                    let status = change.map_or(0, Status::encode);
                    if !keeps {
                        *change = None;
                    }
                    return Ok(Check::Ended(*number, status));
                }
                State::Running { process, .. } => running.push(&*process),
                State::Ended(_) if !ended => {}
                State::Ended(status) => {
                    let result = Check::Ended(*number, status.encode());
                    if !keeps {
                        self.children.remove(index);
                    }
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
            if let State::Running {
                link,
                is_isolated: false,
                ..
            } = state
            {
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

/// Il programma da eseguire in ogni nuovo processo, letto la prima volta che serve.
fn translator<'a>(
    program: &'a mut Option<Program>,
    path: &[u8],
    files: &mut Files,
) -> Result<&'a Program, Errno> {
    if program.is_none() {
        let content = files.read_whole(path)?;
        *program = Some(Program::from_file(&content).map_err(|_| Errno::NoMemory)?);
    }
    program.as_ref().ok_or(Errno::NoMemory)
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
    (translator, program): (&[u8], &Program),
    path: &[u8],
    content: Content<'_>,
    (files, member): (&mut Files, Option<(Vec<u8>, u64)>),
    signals: Ends,
    (terminal, has_network): (Option<&Terminal>, bool),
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
    if has_network && let Some(network) = files.share_network() {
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
    let rights = Rights::START | Rights::DUPLICATE | Rights::TRANSFER;
    if let Ok(program) = program.0.duplicate(rights) {
        send(Kind::Service, TRANSLATOR.as_bytes(), Some(program))?;
    }
    for handle in signals {
        send(Kind::Signals, b"", Some(handle))?;
    }
    send(Kind::Directory, &files.paths.current, None)?;
    for file in files.inheritance(is_copy, member)? {
        let mut handles = file.handles.into_iter();
        send(Kind::File, &file.data, handles.next())?;
        for handle in handles {
            send(Kind::File, b"", Some(handle))?;
        }
    }
    send(Kind::End, b"", None)
}

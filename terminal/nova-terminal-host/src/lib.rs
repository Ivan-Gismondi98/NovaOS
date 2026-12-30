//! Terminale offerto da una finestra ai programmi che vi si eseguono.
//!
//! Chi lo usa consegna i tasti, mostra i byte di [`Host::take_shown`] e chiama [`Host::serve`] quando uno degli oggetti
//! di [`Host::handles`] è pronto. Nessuna operazione attende un programma.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;

use nova_linux_signals::{Ends, FIRST, Link, Member, SIGNALS};
use nova_rt::ipc::{Channel, Event, Handle, Message, Received};
use nova_rt::pipe::{self, Reader, Writer};
use nova_rt::process::{Outcome, Process};
use nova_rt::{CallError, MAX_DATA};
use nova_terminal::{Settings, Signal, Size, Terminal, local};
use nova_terminal_client::protocol as message;

/// Processi collegati insieme. Un'attesa può comprendere 64 oggetti, e chi offre il terminale ne ha altri.
const MAX_CLIENTS: usize = 48;
/// Processi e numeri assegnati.
const MAX_PROCESSES: usize = 256;
/// Byte presi in una volta dai programmi: gli altri attendono, così la finestra resta pronta.
const OUTPUT: usize = 16 * 1024;
/// Richieste di un programma servite in una volta.
const TURN: usize = 16;

/// Segnali di Linux.
const HANG_UP: u64 = 1;
const INTERRUPT: u64 = 2;
const QUIT: u64 = 3;
const CONTINUE: u64 = 18;
const STOP: u64 = 20;
const READS_IN_BACKGROUND: u64 = 21;
const RESIZED: u64 = 28;

struct Entry {
    number: u64,
    group: u64,
    /// Assente finché il processo non è partito.
    member: Option<Member>,
}

/// Ciò che riceve il primo programma, oltre ad argomenti, variabili e cartelle.
pub struct Start {
    /// Canale del servizio [`nova_terminal_client::SERVICE`].
    pub terminal: Channel,
    /// Da consegnare in quest'ordine.
    pub signals: Ends,
    /// Dove scrive ciò che va mostrato, se non lo chiede al terminale.
    pub output: Writer,
    /// Da restituire a [`Host::started`].
    pub token: Token,
}

pub struct Token([Handle; 2]);

pub struct Host {
    terminal: Terminal,
    size: Size,
    clients: Vec<Channel>,
    processes: Vec<Entry>,
    /// Gruppo in primo piano.
    foreground: u64,
    next: u64,
    output: Reader,
    /// Da consegnare ai programmi.
    writer: Writer,
    /// Contiene un byte finché ci sono tasti da leggere.
    ready: (Reader, Writer),
    is_ready: bool,
    /// Il primo programma la segnala al posto di chi lo ha avviato, che non ne ha bisogno.
    inbox: Event,
    /// Chi mostra l'uscita è in ritardo: i programmi che scrivono attendono.
    is_held: bool,
}

impl Host {
    pub fn new(size: Size) -> Result<Self, CallError> {
        let (output, writer) = pipe::create()?;
        Ok(Self {
            terminal: Terminal::new(Settings::default()),
            size,
            clients: Vec::new(),
            processes: Vec::new(),
            foreground: FIRST,
            next: FIRST,
            output,
            writer,
            ready: pipe::create()?,
            is_ready: false,
            inbox: Event::new()?,
            is_held: false,
        })
    }

    /// Prepara il primo programma, che diventa il gruppo in primo piano.
    pub fn prepare(&mut self) -> Result<Start, CallError> {
        let (_, signals, terminal) = Link::new(&self.inbox, 0, 0)?;
        let token = Token(terminal);
        let terminal = self.add_client()?.ok_or(CallError::Limit)?;
        Ok(Start {
            terminal,
            signals,
            output: self.writer.try_clone()?,
            token,
        })
    }

    /// Aggiunge un programma che ha già l'altro capo del canale. Il primo che si dà un numero con
    /// [`nova_terminal_client::Terminal::reserve`] diventa il gruppo in primo piano.
    pub fn accept(&mut self, channel: Channel) -> Result<(), CallError> {
        if self.clients.len() >= MAX_CLIENTS {
            return Err(CallError::Limit);
        }
        self.clients.push(channel);
        Ok(())
    }

    /// Se vero, [`Self::serve`] risponde ai programmi ma non prende ciò che scrivono.
    pub fn hold_output(&mut self, is_held: bool) {
        self.is_held = is_held;
    }

    /// Il primo programma è partito.
    pub fn started(&mut self, Token(signals): Token, process: Process) {
        self.processes.push(Entry {
            number: FIRST,
            group: FIRST,
            member: Member::new(signals, process),
        });
        self.next = FIRST + 1;
    }

    fn first(&self) -> Option<&Member> {
        let first = self.processes.iter().find(|entry| entry.number == FIRST);
        first.and_then(|entry| entry.member.as_ref())
    }

    /// Esito del primo programma, quando finisce. Altri possono essere ancora attivi.
    pub fn outcome(&self) -> Result<Option<Outcome>, CallError> {
        self.first()
            .map_or(Ok(None), |member| member.process().outcome())
    }

    /// Vero se i tasti vanno a un programma avviato dal primo, che di solito è una shell: chiudere la finestra lo
    /// interromperebbe. Può essere nel gruppo della shell o in uno suo.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        for entry in &self.processes {
            let is_foreground = entry.group == self.foreground;
            if entry.number == FIRST {
                if !is_foreground {
                    return true;
                }
            } else if is_foreground && entry.member.as_ref().is_some_and(is_running) {
                return true;
            }
        }
        false
    }

    /// Vero se è il terminale a comporre le righe. Una shell che ha una riga propria lo chiede solo mentre esegue.
    #[must_use]
    pub fn composes_lines(&self) -> bool {
        self.terminal.settings().has(local::CANONICAL)
    }

    /// Oggetti da attendere. Cambiano dopo ogni [`Self::serve`].
    pub fn handles(&self) -> impl Iterator<Item = &Handle> {
        let output = (!self.is_held && !self.terminal.is_paused()).then_some(&self.output.0);
        let first = self.first().map(|member| &member.process().0);
        let clients = self.clients.iter().map(|client| &client.0);
        output.into_iter().chain(first).chain(clients)
    }

    /// Byte da mostrare.
    pub fn take_shown(&mut self) -> Vec<u8> {
        self.terminal.take_shown()
    }

    /// Tasti premuti dall'utente, come byte.
    pub fn type_bytes(&mut self, bytes: &[u8]) {
        let mut signals = Vec::new();
        self.terminal
            .type_bytes(bytes, |signal| signals.push(signal));
        for signal in signals {
            let signal = match signal {
                Signal::Interrupt => INTERRUPT,
                Signal::Quit => QUIT,
                Signal::Stop => STOP,
            };
            self.send(self.foreground, signal);
        }
        self.update_ready();
    }

    /// Byte che conviene passare insieme a [`Self::type_bytes`]: gli altri si perderebbero.
    #[must_use]
    pub fn room(&self) -> usize {
        self.terminal.room()
    }

    /// La finestra ha un'altra dimensione.
    pub fn resize(&mut self, size: Size) {
        if self.size != size {
            self.size = size;
            self.send(self.foreground, RESIZED);
        }
    }

    /// La finestra si chiude: tutti i programmi ne sono avvisati, e di solito finiscono.
    pub fn hang_up(&self) {
        for member in self
            .processes
            .iter()
            .filter_map(|entry| entry.member.as_ref())
        {
            member.send(HANG_UP);
            member.send(CONTINUE);
        }
    }

    /// Ferma chi è ancora attivo dopo [`Self::hang_up`].
    pub fn stop(&self) {
        let members = self.processes.iter();
        for member in members.filter_map(|entry| entry.member.as_ref()) {
            // Uno già finito non è un errore.
            let _ = member.process().stop();
        }
    }

    /// Risponde ai programmi e prende ciò che hanno scritto.
    pub fn serve(&mut self) {
        let mut index = 0;
        while index < self.clients.len() {
            if self.serve_client(index) {
                index += 1;
            } else {
                self.clients.swap_remove(index);
            }
        }
        self.take_output();
        self.update_ready();
        self.processes.retain(|entry| {
            // L'esito del primo va conservato.
            entry.number == FIRST || entry.member.as_ref().is_none_or(is_running)
        });
    }

    /// Falso se il programma non c'è più o non segue il protocollo.
    fn serve_client(&mut self, index: usize) -> bool {
        for _ in 0..TURN {
            let mut data = [0; MAX_DATA];
            let received = self.clients[index].receive(&mut data, Some(Duration::ZERO));
            let received = match received {
                Ok(received) if received.protocol == message::PROTOCOL => received,
                Err(CallError::TimedOut | CallError::Busy) => return true,
                _ => return false,
            };
            let length = received.length;
            let mut reply = Reply::default();
            reply.kind = self
                .answer(received, &data[..length], &mut reply)
                .unwrap_or(message::REFUSED);
            let mut message = Message {
                protocol: message::PROTOCOL,
                kind: reply.kind,
                data: &reply.data[..reply.length],
                handles: reply.handles,
            };
            // Un programma attende ogni risposta prima di un'altra richiesta: la coda non è mai piena.
            if self.clients[index]
                .send(&mut message, Some(Duration::ZERO))
                .is_err()
            {
                return false;
            }
        }
        true
    }

    /// Tipo della risposta. `None` se la richiesta è errata o non si può soddisfare.
    fn answer(&mut self, received: Received, data: &[u8], reply: &mut Reply) -> Option<u32> {
        let numbers = data.as_chunks().0;
        let number = |index: usize| numbers.get(index).map(|bytes| u64::from_le_bytes(*bytes));
        match received.kind {
            message::CONNECT => {
                let ready = self.ready.0.try_clone().ok()?;
                let output = self.writer.try_clone().ok()?;
                reply.handles = [Some(ready.0), Some(output.0), None, None];
            }
            message::SHARE => {
                let channel = self.add_client().ok()??;
                reply.handles[0] = Some(channel.0);
            }
            message::READ => {
                let (process, length, can_wait) = (number(0)?, number(1)?, number(2)? != 0);
                return Some(self.read(process, length, can_wait, reply));
            }
            message::AVAILABLE => reply.set(&(self.terminal.available() as u64).to_le_bytes()),
            message::SETTINGS => reply.set(&self.terminal.settings().encode()),
            message::SET_SETTINGS => {
                let (discards, settings) = data.split_first()?;
                // Ciò che è già stato scritto segue le impostazioni precedenti.
                self.take_output();
                if *discards != 0 {
                    self.terminal.discard_input();
                }
                self.terminal
                    .set(Settings::decode(settings.try_into().ok()?));
                self.update_ready();
            }
            message::DISCARD => {
                self.terminal.discard_input();
                self.update_ready();
            }
            message::SIZE => reply.set(&self.size.encode()),
            message::SET_SIZE => self.resize(Size::decode(data.try_into().ok()?)),
            message::FOREGROUND => reply.set(&self.foreground.to_le_bytes()),
            message::SET_FOREGROUND => self.foreground = number(0)?,
            message::NUMBER => {
                let parent = number(0)?;
                if parent != 0 {
                    if self.processes.len() >= MAX_PROCESSES {
                        return None;
                    }
                    let number = self.next;
                    let group = self.entry(parent).map_or(number, |entry| entry.group);
                    self.processes.push(Entry {
                        number,
                        group,
                        member: None,
                    });
                }
                reply.set(&self.next.to_le_bytes());
                self.next += 1;
            }
            message::ADD => {
                let [Some(memory), Some(event), Some(process), _] = received.handles else {
                    return None;
                };
                let member = Member::new([memory, event], Process(process))?;
                let Some(entry) = self.entry(number(0)?) else {
                    return Some(message::NOT_FOUND);
                };
                entry.member = Some(member);
            }
            message::REMOVE => {
                let removed = number(0)?;
                self.processes
                    .retain(|entry| entry.number != removed || entry.member.is_some());
            }
            message::GROUP => match self.entry(number(0)?) {
                Some(entry) => reply.set(&entry.group.to_le_bytes()),
                None => return Some(message::NOT_FOUND),
            },
            message::SET_GROUP => {
                let group = number(1)?;
                match self.entry(number(0)?) {
                    Some(entry) => entry.group = group,
                    None => return Some(message::NOT_FOUND),
                }
            }
            message::SIGNAL => {
                let (group, signal) = (number(0)?, number(1)?);
                if signal > SIGNALS as u64 {
                    return None;
                }
                if !self.send(group, signal) {
                    return Some(message::NOT_FOUND);
                }
            }
            _ => return None,
        }
        Some(message::DONE)
    }

    fn entry(&mut self, number: u64) -> Option<&mut Entry> {
        self.processes
            .iter_mut()
            .find(|entry| entry.number == number)
    }

    fn read(&mut self, process: u64, length: u64, can_wait: bool, reply: &mut Reply) -> u32 {
        let group = self.entry(process).map(|entry| entry.group);
        if group.is_some_and(|group| group != self.foreground) {
            self.send(group.unwrap_or_default(), READS_IN_BACKGROUND);
            return message::BACKGROUND;
        }
        let length = length.min(MAX_DATA as u64) as usize;
        if (!can_wait || self.terminal.is_readable(length))
            && let Some(count) = self.terminal.read(&mut reply.data[..length])
        {
            reply.length = count;
            self.update_ready();
            return message::TYPED;
        }
        match self.terminal.settings().patience() {
            Some(time) => {
                reply.set(&[time]);
                message::WAIT
            }
            // Il programma vuole solo sapere se c'è qualcosa.
            None => message::TYPED,
        }
    }

    /// Falso se il gruppo non ha processi.
    fn send(&self, group: u64, signal: u64) -> bool {
        let mut is_found = false;
        for entry in self.processes.iter().filter(|entry| entry.group == group) {
            is_found = true;
            if let Some(member) = &entry.member
                && signal != 0
            {
                member.send(signal);
            }
        }
        is_found
    }

    fn add_client(&mut self) -> Result<Option<Channel>, CallError> {
        if self.clients.len() >= MAX_CLIENTS {
            return Ok(None);
        }
        let [near, far] = Channel::pair()?;
        self.clients.push(near);
        Ok(Some(far))
    }

    fn take_output(&mut self) {
        let mut buffer = [0; 1024];
        let mut total = 0;
        while total < OUTPUT && !self.is_held && !self.terminal.is_paused() {
            match self.output.try_read(&mut buffer) {
                Ok(count) if count > 0 => {
                    self.terminal.write(&buffer[..count]);
                    total += count;
                }
                _ => return,
            }
        }
    }

    fn update_ready(&mut self) {
        let is_ready = self.terminal.is_readable(usize::MAX);
        if is_ready == self.is_ready {
            return;
        }
        let result = if is_ready {
            self.ready.1.try_write(&[1])
        } else {
            self.ready.0.try_read(&mut [0])
        };
        // Un programma scorretto può aver letto il byte: allora manca, come deve essere.
        if result.is_ok() || !is_ready {
            self.is_ready = is_ready;
        }
    }
}

fn is_running(member: &Member) -> bool {
    matches!(member.process().outcome(), Ok(None))
}

struct Reply {
    kind: u32,
    data: [u8; MAX_DATA],
    length: usize,
    handles: [Option<Handle>; 4],
}

impl Default for Reply {
    fn default() -> Self {
        Self {
            kind: message::REFUSED,
            data: [0; MAX_DATA],
            length: 0,
            handles: Default::default(),
        }
    }
}

impl Reply {
    fn set(&mut self, data: &[u8]) {
        self.data[..data.len()].copy_from_slice(data);
        self.length = data.len();
    }
}

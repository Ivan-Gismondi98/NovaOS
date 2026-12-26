//! Programmi avviati dal programma. Ognuno è un processo di NOVA OS, con le stesse cartelle.
//!
//! Linux crea un processo copiando quello attuale, poi la copia esegue un altro programma. Qui il secondo passo
//! è reale e il primo no: tra i due è lo stesso thread a fare la parte della copia, mentre l'originale attende.
//! Funziona perché chi usa `vfork`, come le librerie C per avviare un programma, chiede proprio questo.

use alloc::vec::Vec;
use core::time::Duration;

use nova_linux_abi::Errno;
use nova_program::startup::{Kind, send};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::process::{Launch, Outcome, Process, Program};

use crate::files::Files;

/// Numero del primo processo. I successivi crescono da quello che li avvia.
pub(crate) const FIRST: u64 = 100;
/// Processi avviati e non ancora attesi: se ne possono attendere 64 insieme.
const MAX_CHILDREN: usize = 60;
/// Pagine per un nuovo processo, dalla scelta migliore. Si sottraggono a questo finché non termina.
const PAGES: [u64; 3] = [4096, 2048, 1024];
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
}

impl Status {
    /// Codice di uscita del processo di NOVA OS.
    pub(crate) fn code(self) -> u32 {
        match self {
            Self::Code(code) => code.into(),
            Self::Signal(signal) => SIGNAL_CODE + u32::from(signal),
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
        }
    }
}

enum State {
    Running {
        process: Process,
        /// Segnale con cui è stato fermato.
        signal: Option<u8>,
    },
    Ended(Status),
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
}

impl Processes {
    pub(crate) fn new(number: u64, parent: u64, path: Vec<u8>) -> Self {
        Self {
            number,
            parent,
            children: Vec::new(),
            next: number + 1,
            path,
            translator: None,
        }
    }

    /// Numero per un nuovo processo.
    pub(crate) fn reserve(&mut self) -> Result<u64, Errno> {
        if self.children.len() >= MAX_CHILDREN {
            return Err(Errno::TryAgain);
        }
        let number = self.next;
        self.next += 1;
        Ok(number)
    }

    pub(crate) fn add_ended(&mut self, number: u64, status: Status) {
        self.children.push((number, State::Ended(status)));
    }

    /// Avvia il programma, che `load::examine` ha già controllato.
    pub(crate) fn start(
        &mut self,
        number: u64,
        path: &[u8],
        arguments: &[Vec<u8>],
        variables: &[Vec<u8>],
        files: &mut Files,
    ) -> Result<(), Errno> {
        if self.translator.is_none() {
            let content = files.read_whole(&self.path)?;
            let program = Program::from_file(&content).map_err(|_| Errno::NoMemory)?;
            self.translator = Some(program);
        }
        let translator = self.translator.as_ref().ok_or(Errno::NoMemory)?;
        let (process, channel) = start(translator, [number, self.number])?;
        let result = give(&channel, &self.path, path, arguments, variables, files);
        if let Err(error) = result {
            let _ = process.stop();
            return Err(error);
        }
        let state = State::Running {
            process,
            signal: None,
        };
        self.children.push((number, state));
        Ok(())
    }

    /// Attende un processo, o uno qualsiasi. Senza `waits` restituisce subito `None` se nessuno è finito.
    pub(crate) fn wait(
        &mut self,
        wanted: Option<u64>,
        waits: bool,
    ) -> Result<Option<(u64, u32)>, Errno> {
        let matches = |number: u64| wanted.is_none_or(|wanted| wanted == number);
        loop {
            for (number, state) in &mut self.children {
                if matches(*number)
                    && let State::Running { process, signal } = state
                    && let Some(outcome) = process.outcome().map_err(|_| Errno::Io)?
                {
                    let status = match (outcome, signal) {
                        (Outcome::Stopped, Some(signal)) => Status::Signal(*signal),
                        _ => Status::from_outcome(outcome),
                    };
                    *state = State::Ended(status);
                }
            }
            let ended = self
                .children
                .iter()
                .position(|(number, state)| matches(*number) && matches!(state, State::Ended(_)));
            if let Some(index) = ended
                && let (number, State::Ended(status)) = self.children.remove(index)
            {
                return Ok(Some((number, status.encode())));
            }
            let running: Vec<&Handle> = self
                .children
                .iter()
                .filter_map(|(number, state)| match state {
                    State::Running { process, .. } if matches(*number) => Some(&process.0),
                    _ => None,
                })
                .collect();
            if running.is_empty() {
                return Err(Errno::NoChild);
            }
            if !waits {
                return Ok(None);
            }
            wait(&running, None).map_err(|_| Errno::Io)?;
        }
    }

    /// Ferma un processo avviato da questo. Nessun segnale può raggiungere una sua funzione.
    pub(crate) fn signal(&mut self, number: u64, signal: u8) -> Result<(), Errno> {
        let child = self.children.iter_mut().find(|child| child.0 == number);
        let (_, state) = child.ok_or(Errno::Search)?;
        if let State::Running {
            process,
            signal: sent,
        } = state
            && signal != 0
        {
            process.stop().map_err(|_| Errno::Io)?;
            sent.get_or_insert(signal);
        }
        Ok(())
    }
}

fn start(translator: &Program, arguments: [u64; 2]) -> Result<(Process, Channel), Errno> {
    for pages in PAGES {
        let [near, far] = Channel::pair().map_err(|_| Errno::NoMemory)?;
        let launch = Launch {
            pages,
            arguments,
            can_place: true,
            ..Launch::ORDINARY
        };
        match translator.start_with(&launch, Some(far.0)) {
            Ok(process) => return Ok((process, near)),
            Err(CallError::Memory) => {}
            Err(CallError::Limit) => return Err(Errno::TryAgain),
            Err(_) => return Err(Errno::Io),
        }
    }
    Err(Errno::NoMemory)
}

/// Consegna al nuovo processo tutto ciò che deve avere.
fn give(
    channel: &Channel,
    translator: &[u8],
    path: &[u8],
    arguments: &[Vec<u8>],
    variables: &[Vec<u8>],
    files: &mut Files,
) -> Result<(), Errno> {
    let send = |kind, data: &[u8], handle| {
        send(channel, kind, data, handle, TIMEOUT).map_err(|_| Errno::Io)
    };
    for argument in [translator, path] {
        send(Kind::Argument, argument, None)?;
    }
    for argument in arguments {
        send(Kind::Argument, argument, None)?;
    }
    for variable in variables {
        send(Kind::Variable, variable, None)?;
    }
    for (name, folder) in files.share()? {
        send(Kind::Folder, &name, Some(folder.0))?;
    }
    send(Kind::Directory, &files.paths.current, None)?;
    for (data, handle) in files.inheritance()? {
        send(Kind::File, &data, handle)?;
    }
    send(Kind::End, b"", None)
}

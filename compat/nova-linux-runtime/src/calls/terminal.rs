//! Terminale del programma e gruppi di processi, che esistono solo per lui.

use alloc::rc::Rc;
use alloc::vec;
use core::ptr;

use nova_linux_abi::Errno;
use nova_linux_signals::{FIRST, bit};
use nova_rt::ipc::Channel;
use nova_rt::pipe;
use nova_terminal_client::{Error, Read, Settings, Size, Terminal};

use super::Linux;
use crate::consoles::Master;
use crate::files::{Files, INPUT, Open};
use crate::threads::is_past;

const READS_IN_BACKGROUND: u64 = 21;
const WRITES_IN_BACKGROUND: u64 = 22;

/// Richieste di `ioctl`.
mod request {
    /// Solo per chi ha creato il terminale: numero, blocco dell'altro lato, e apertura di quello.
    pub(super) const NUMBER: u64 = 0x8004_5430;
    pub(super) const LOCK: u64 = 0x4004_5431;
    pub(super) const OTHER_SIDE: u64 = 0x5441;
    pub(super) const GET: u64 = 0x5401;
    pub(super) const SET: u64 = 0x5402;
    pub(super) const SET_AFTER_OUTPUT: u64 = 0x5403;
    pub(super) const SET_AND_DISCARD: u64 = 0x5404;
    pub(super) const WAIT_FOR_OUTPUT: u64 = 0x5409;
    pub(super) const FLOW: u64 = 0x540a;
    pub(super) const DISCARD: u64 = 0x540b;
    pub(super) const GET_FOREGROUND: u64 = 0x540f;
    pub(super) const SET_FOREGROUND: u64 = 0x5410;
    pub(super) const GET_SIZE: u64 = 0x5413;
    pub(super) const SET_SIZE: u64 = 0x5414;
    pub(super) const AVAILABLE: u64 = 0x541b;
    pub(super) const LEAVE: u64 = 0x5422;
    pub(super) const GET_SESSION: u64 = 0x5429;
    /// Come le prime quattro, con le velocità in fondo.
    pub(super) const GET_2: u64 = 0x802c_542a;
    pub(super) const SET_2: u64 = 0x402c_542b;
    pub(super) const SET_AFTER_OUTPUT_2: u64 = 0x402c_542c;
    pub(super) const SET_AND_DISCARD_2: u64 = 0x402c_542d;
}

/// Velocità che un terminale simulato dichiara, in ingresso e in uscita.
const SPEED: u32 = 38_400;

fn convert(error: Error) -> Errno {
    match error {
        Error::NotFound => Errno::Search,
        Error::Refused => Errno::Invalid,
        Error::Closed => Errno::Io,
    }
}

impl Linux {
    pub(super) fn read_terminal(
        &mut self,
        terminal: &Terminal,
        open: Rc<Open>,
        address: u64,
        length: u64,
        waits: bool,
    ) -> Result<u64, Errno> {
        let target = self.memory.write(address, length)?;
        if target.is_empty() {
            return Ok(0);
        }
        self.files.count(&open, 0);
        let can_wait = open.waits() && waits;
        let result = terminal.read(self.processes.number, target, can_wait);
        let timeout = match result.map_err(convert)? {
            Read::Typed(count) => return Ok(count as u64),
            Read::Background => {
                // Chi non vuole sospendersi non può leggere.
                if self.refuses(READS_IN_BACKGROUND) {
                    return Err(Errno::Io);
                }
                // Il segnale è già arrivato, e il programma si sospende prima di riprovare.
                self.pause = Some(Files::pause(vec![(open, INPUT)], None));
                return Ok(0);
            }
            Read::Wait(_) if !can_wait => return Err(Errno::TryAgain),
            Read::Wait(timeout) => timeout,
        };
        let deadline = self.thread.progress.deadline(|| Ok(timeout))?;
        if !is_past(deadline) {
            self.pause = Some(Files::pause(vec![(open, INPUT)], deadline));
        }
        Ok(0)
    }

    /// Il programma ignora o blocca un segnale.
    fn refuses(&self, signal: u64) -> bool {
        self.is_ignored(signal) || self.thread.signals.blocked.get() & bit(signal) != 0
    }

    /// Falso se il processo non è in primo piano nel proprio terminale: ha ricevuto un segnale che lo sospende, poi riproverà.
    fn can_change(&mut self, terminal: &Terminal) -> Result<bool, Errno> {
        let own = self.processes.terminal();
        let is_own = own.is_some_and(|own| ptr::eq(own, terminal));
        if !is_own || self.refuses(WRITES_IN_BACKGROUND) {
            return Ok(true);
        }
        let group = self.group(0)?;
        if terminal.foreground().map_err(convert)? == group {
            return Ok(true);
        }
        terminal
            .signal(group, WRITES_IN_BACKGROUND)
            .map_err(convert)?;
        self.pause = Some(Files::pause(vec![], None));
        Ok(false)
    }

    /// Richieste per il lato di chi ha creato il terminale. Le altre riguardano entrambi.
    pub(super) fn control_console(
        &mut self,
        master: &Master,
        command: u64,
        value: u64,
    ) -> Result<u64, Errno> {
        match command {
            request::NUMBER => {
                let target = self.memory.write(value, 4)?;
                target.copy_from_slice(&(master.number as u32).to_le_bytes());
                Ok(0)
            }
            request::LOCK => {
                let is_locked = self.memory.read(value, 4)?.iter().any(|byte| *byte != 0);
                master.is_locked.set(is_locked);
                Ok(0)
            }
            request::OTHER_SIDE => self.files.open_other_side(master.number, value),
            _ => self.control_terminal(&master.terminal, command, value),
        }
    }

    /// Crea un terminale per altri programmi.
    pub(super) fn open_console(&mut self, options: u64) -> Result<u64, Errno> {
        let failed = |_| Errno::NoMemory;
        let [near, far] = Channel::pair().map_err(failed)?;
        let (typed, keys) = pipe::create().map_err(failed)?;
        let (shown, output) = pipe::create().map_err(failed)?;
        self.processes
            .start_console(&mut self.files, (typed, output), far)?;
        let terminal = Terminal::connect(near).map_err(convert)?;
        self.files.add_console(terminal, (keys, shown), options)
    }

    /// Il terminale diventa quello di questo processo. Vale per una copia di chi lo ha creato: vedere `Processes::start`.
    pub(super) fn take_terminal(&mut self, open: &Rc<Open>) -> Result<u64, Errno> {
        if self.original.is_some() {
            return Err(Errno::Permission);
        }
        if let Some((terminal, number)) = self.files.adopt(open)? {
            self.processes.adopt(terminal, number);
            self.thread.number = number;
            self.thread.signals.number.set(number);
        }
        Ok(0)
    }

    pub(super) fn control_terminal(
        &mut self,
        terminal: &Terminal,
        command: u64,
        value: u64,
    ) -> Result<u64, Errno> {
        let number = match command {
            request::GET | request::GET_2 => {
                let settings = terminal.settings().map_err(convert)?.encode();
                let target = self.memory.write(value, settings.len() as u64)?;
                target.copy_from_slice(&settings);
                if command == request::GET_2 {
                    let speeds = value + settings.len() as u64;
                    for target in self.memory.write(speeds, 8)?.as_chunks_mut().0 {
                        *target = SPEED.to_le_bytes();
                    }
                }
                return Ok(0);
            }
            request::SET
            | request::SET_AFTER_OUTPUT
            | request::SET_AND_DISCARD
            | request::SET_2
            | request::SET_AFTER_OUTPUT_2
            | request::SET_AND_DISCARD_2 => {
                let data = self.memory.read(value, Settings::LENGTH as u64)?;
                let settings = Settings::decode(data.try_into().map_err(|_| Errno::Fault)?);
                if self.can_change(terminal)? {
                    let discards =
                        [request::SET_AND_DISCARD, request::SET_AND_DISCARD_2].contains(&command);
                    terminal.set(&settings, discards).map_err(convert)?;
                }
                return Ok(0);
            }
            request::DISCARD => {
                // Ciò che è già stato scritto viene comunque mostrato.
                const OUTPUT: u64 = 1;
                if value != OUTPUT {
                    terminal.discard_input().map_err(convert)?;
                }
                return Ok(0);
            }
            // L'uscita viene mostrata nell'ordine in cui è scritta, e il terminale è sempre quello.
            request::WAIT_FOR_OUTPUT | request::FLOW | request::LEAVE => {
                return Ok(0);
            }
            request::GET_SIZE => {
                let size = terminal.size().map_err(convert)?.encode();
                let target = self.memory.write(value, size.len() as u64)?;
                target.copy_from_slice(&size);
                return Ok(0);
            }
            request::SET_SIZE => {
                let data = self.memory.read(value, Size::LENGTH as u64)?;
                let size = Size::decode(data.try_into().map_err(|_| Errno::Fault)?);
                terminal.set_size(size).map_err(convert)?;
                return Ok(0);
            }
            request::SET_FOREGROUND => {
                let group = self.memory.read(value, 4)?;
                let group = i32::from_le_bytes(group.try_into().map_err(|_| Errno::Fault)?);
                let group = u64::try_from(group).map_err(|_| Errno::Invalid)?;
                if self.can_change(terminal)? {
                    terminal.set_foreground(group).map_err(convert)?;
                }
                return Ok(0);
            }
            request::GET_FOREGROUND => terminal.foreground().map_err(convert)?,
            request::GET_SESSION => self.session(),
            request::AVAILABLE => terminal.available().map_err(convert)?,
            _ => return Err(Errno::NotTerminal),
        };
        let target = self.memory.write(value, 4)?;
        target.copy_from_slice(&(number as u32).to_le_bytes());
        Ok(0)
    }

    /// Gruppo di un processo, zero per questo. Senza un terminale ognuno crede di guidare il proprio.
    pub(super) fn group(&self, number: u64) -> Result<u64, Errno> {
        let number = self.or_own(number);
        match self.processes.terminal() {
            Some(terminal) => terminal.group(number).map_err(convert),
            None => Ok(self.shown(self.processes.number)),
        }
    }

    pub(super) fn set_group(&self, number: u64, group: u64) -> Result<u64, Errno> {
        let number = self.or_own(number);
        if let Some(terminal) = self.processes.terminal() {
            let group = if group == 0 { number } else { group };
            terminal.set_group(number, group).map_err(convert)?;
        }
        Ok(0)
    }

    /// Tutti i processi di un terminale appartengono alla stessa.
    pub(super) fn session(&self) -> u64 {
        match self.processes.terminal() {
            Some(_) => FIRST,
            None => self.shown(self.processes.number),
        }
    }

    fn or_own(&self, number: u64) -> u64 {
        match number as u32 {
            0 => self.processes.number,
            number => number.into(),
        }
    }

    /// Segnale a un gruppo, zero per il proprio. `None` senza un terminale.
    pub(super) fn signal_group(&self, group: u64, signal: u64) -> Option<Result<u64, Errno>> {
        let terminal = self.processes.terminal()?;
        let group = match group {
            0 => match self.group(0) {
                Ok(group) => group,
                Err(error) => return Some(Err(error)),
            },
            _ => group,
        };
        let result = terminal.signal(group, signal);
        Some(result.map(|()| 0).map_err(convert))
    }
}

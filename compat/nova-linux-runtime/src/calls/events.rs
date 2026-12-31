//! Attese su più file: `poll`, `select`, `epoll` ed `eventfd`.

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;
use core::time::Duration;

use nova_linux_abi::Errno;

use super::arch::{EVENT, EVENT_DATA};
use super::{HERE, Linux, MAX_PARTS, duration};
use crate::files::{BROKEN, ENDED, Files, HUNG_UP, INPUT, MAX_FILES, OUTPUT, Source};
use crate::polls::{Change, Poll};
use crate::threads::is_past;
use crate::timers::Timer;

impl Linux {
    /// Attesa in millisecondi, senza limite se negativa.
    pub(super) fn milliseconds(time: u64) -> Option<Duration> {
        u64::try_from(time as i32).ok().map(Duration::from_millis)
    }

    /// Attesa scritta come secondi e nanosecondi, senza limite se manca.
    pub(super) fn optional_time(&self, address: u64) -> Result<Option<Duration>, Errno> {
        match address {
            0 => Ok(None),
            _ => duration(self.memory.read_words(address)?).map(Some),
        }
    }

    /// Attende che almeno un file sia pronto.
    pub(super) fn poll(
        &mut self,
        list: u64,
        count: u64,
        timeout: Option<Duration>,
    ) -> Result<u64, Errno> {
        if count > MAX_PARTS {
            return Err(Errno::Invalid);
        }
        let deadline = self.thread.progress.deadline(|| Ok(timeout))?;
        self.files.look();
        let mut ready = 0;
        let mut pending = Vec::new();
        for entry in self.memory.write(list, count * 8)?.as_chunks_mut::<8>().0 {
            let [a, b, c, d, wanted @ .., _, _] = *entry;
            let wanted = u16::from_le_bytes(wanted);
            let mut answer = 0;
            // Un numero negativo si ignora.
            if let Ok(file) = u64::try_from(i32::from_le_bytes([a, b, c, d])) {
                answer = self.files.readiness(file, wanted);
                if answer == 0 {
                    pending.push((self.files.get(file)?, wanted));
                }
            }
            entry[6..].copy_from_slice(&answer.to_le_bytes());
            ready += u64::from(answer != 0);
        }
        if ready == 0 && !is_past(deadline) {
            self.pause = Some(Files::pause(pending, deadline));
        }
        Ok(ready)
    }

    /// Come [`Self::poll`], con un bit per file. Gli insiemi sono letture, scritture e casi eccezionali, che non
    /// esistono.
    pub(super) fn select(
        &mut self,
        count: u64,
        sets: [u64; 3],
        timeout: Option<Duration>,
    ) -> Result<u64, Errno> {
        if count > MAX_FILES as u64 {
            return Err(Errno::Invalid);
        }
        let deadline = self.thread.progress.deadline(|| Ok(timeout))?;
        self.files.look();
        let length = 8 * count.div_ceil(64);
        let mut wanted = Vec::new();
        for address in sets {
            wanted.push(match address {
                0 => alloc::vec![0; length as usize],
                _ => self.memory.write(address, length)?.to_vec(),
            });
        }
        let has = |set: &[u8], file: u64| set[file as usize / 8] >> (file % 8) & 1 != 0;
        let mut results =
            [const { Vec::new() }; 3].map(|_: Vec<u8>| alloc::vec![0; length as usize]);
        let mut ready = 0;
        let mut pending = Vec::new();
        for file in 0..count {
            let [reads, writes, special] = [0, 1, 2].map(|set| has(&wanted[set], file));
            if !(reads || writes || special) {
                continue;
            }
            let open = self.files.get(file)?;
            let events = if reads { INPUT } else { 0 } | if writes { OUTPUT } else { 0 };
            let found = self.files.events(&open, events);
            let is_over = found & (HUNG_UP | BROKEN) != 0;
            for (set, is_ready) in [
                (0, reads && (is_over || found & INPUT != 0)),
                (1, writes && (found & (OUTPUT | BROKEN) != 0)),
            ] {
                if is_ready {
                    results[set][file as usize / 8] |= 1 << (file % 8);
                    ready += 1;
                }
            }
            pending.push((open, events));
        }
        if ready == 0 && !is_past(deadline) {
            self.pause = Some(Files::pause(pending, deadline));
            return Ok(0);
        }
        for (address, result) in sets.into_iter().zip(&results) {
            if address != 0 {
                self.memory.write(address, length)?.copy_from_slice(result);
            }
        }
        Ok(ready)
    }

    pub(super) fn create_poll(&mut self, options: u64) -> Result<u64, Errno> {
        self.files.add(Source::Poll(Poll::default()), options)
    }

    pub(super) fn create_counter(&mut self, value: u64, options: u64) -> Result<u64, Errno> {
        const ONE_AT_A_TIME: u64 = 1;
        let is_single = options & ONE_AT_A_TIME != 0;
        let counter = Source::Counter(Cell::new(u64::from(value as u32)), is_single);
        self.files.add(counter, options & !ONE_AT_A_TIME)
    }

    /// Una sveglia, con uno degli orologi noti.
    pub(super) fn create_timer(&mut self, clock: u64, options: u64) -> Result<u64, Errno> {
        super::clock(clock)?;
        self.files.add(Source::Timer(Timer::new(clock)), options)
    }

    /// Intervallo e tempo che manca, come li scrive `timerfd_gettime`.
    pub(super) fn read_timer(&mut self, file: u64, target: u64) -> Result<u64, Errno> {
        let open = self.files.get(file)?;
        let Source::Timer(timer) = &open.source else {
            return Err(Errno::Invalid);
        };
        let [rest, interval] = timer.rest();
        let words = [interval, rest].map(|time| [time.as_secs(), time.subsec_nanos().into()]);
        self.memory.write_words(target, words.as_flattened())?;
        Ok(0)
    }

    /// `is_absolute` se la scadenza è un'ora e non un'attesa.
    pub(super) fn change_timer(&mut self, arguments: [u64; 4]) -> Result<u64, Errno> {
        const ABSOLUTE: u64 = 1;
        let [file, options, new, old] = arguments;
        let open = self.files.get(file)?;
        let Source::Timer(timer) = &open.source else {
            return Err(Errno::Invalid);
        };
        // La seconda opzione avvisa se cambia l'ora, che qui non cambia mentre un programma attende.
        if options & !(ABSOLUTE | 2) != 0 {
            return Err(Errno::Invalid);
        }
        let interval = duration(self.memory.read_words(new)?)?;
        let time = duration(self.memory.read_words(new.wrapping_add(16))?)?;
        if old != 0 {
            self.read_timer(file, old)?;
        }
        let next = match time {
            Duration::ZERO => None,
            time if options & ABSOLUTE != 0 => {
                let rest = time.saturating_sub(super::clock(timer.clock)?);
                nova_rt::now().checked_add(rest)
            }
            time => nova_rt::now().checked_add(time),
        };
        timer.set(next, interval);
        self.files.moved.borrow_mut().push(Rc::as_ptr(&open));
        Ok(0)
    }

    pub(super) fn add_watch(&mut self, file: u64, path: u64, options: u64) -> Result<u64, Errno> {
        let open = self.files.get(file)?;
        let Source::Watcher(watcher) = &open.source else {
            return Err(Errno::Invalid);
        };
        let path = self.memory.read_path(path)?;
        let path = self.files.resolve(HERE, &path)?;
        let number = watcher.add(&mut self.files, path, options)?;
        // Chi attende deve sapere quando guardare.
        self.files.moved.borrow_mut().push(Rc::as_ptr(&open));
        Ok(number)
    }

    pub(super) fn remove_watch(&mut self, file: u64, number: u64) -> Result<u64, Errno> {
        let open = self.files.get(file)?;
        let Source::Watcher(watcher) = &open.source else {
            return Err(Errno::Invalid);
        };
        watcher.remove(number)?;
        self.files.moved.borrow_mut().push(Rc::as_ptr(&open));
        Ok(0)
    }

    pub(super) fn change_poll(
        &mut self,
        poll: u64,
        operation: u64,
        file: u64,
        address: u64,
    ) -> Result<u64, Errno> {
        let holder = self.files.get(poll)?;
        let Source::Poll(poll) = &holder.source else {
            return Err(Errno::Invalid);
        };
        let open = self.files.get(file)?;
        match open.source {
            // Un file ordinario è sempre pronto: attenderlo non ha senso.
            Source::File { .. } | Source::Directory { .. } => return Err(Errno::Permission),
            _ if alloc::rc::Rc::ptr_eq(&holder, &open) => return Err(Errno::Invalid),
            _ => {}
        }
        let read = || {
            let bytes = self.memory.read(address, EVENT as u64)?;
            let options = bytes.first_chunk().ok_or(Errno::Fault)?;
            let data = bytes[EVENT_DATA..].first_chunk().ok_or(Errno::Fault)?;
            Ok((u32::from_le_bytes(*options), u64::from_le_bytes(*data)))
        };
        let change = match operation {
            1 => read().map(|(options, data)| Change::Add(options, data))?,
            2 => Change::Remove,
            3 => read().map(|(options, data)| Change::Replace(options, data))?,
            _ => return Err(Errno::Invalid),
        };
        poll.change(file, &open, &change)?;
        // Chi sta attendendo deve considerare il nuovo elenco.
        self.files.moved.borrow_mut().push(Rc::as_ptr(&holder));
        Ok(0)
    }

    pub(super) fn wait_for_events(
        &mut self,
        poll: u64,
        target: u64,
        limit: u64,
        timeout: Option<Duration>,
    ) -> Result<u64, Errno> {
        let limit = match limit as i32 {
            1.. => limit.min(MAX_PARTS),
            _ => return Err(Errno::Invalid),
        };
        let open = self.files.get(poll)?;
        let Source::Poll(poll) = &open.source else {
            return Err(Errno::Invalid);
        };
        // Prima di comunicare eventi che poi andrebbero persi.
        self.memory.write(target, limit * EVENT as u64)?;
        let deadline = self.thread.progress.deadline(|| Ok(timeout))?;
        self.files.look();
        let ready = poll.collect(&self.files, limit as usize, false);
        if ready.is_empty() && !is_past(deadline) {
            self.pause = Some(Files::pause(vec![(Rc::clone(&open), INPUT)], deadline));
            return Ok(0);
        }
        let mut data = Vec::new();
        for (events, value) in &ready {
            const KNOWN: u16 = INPUT | OUTPUT | BROKEN | HUNG_UP | ENDED;
            let mut event = [0; EVENT];
            event[..4].copy_from_slice(&(events & u32::from(KNOWN)).to_le_bytes());
            event[EVENT_DATA..].copy_from_slice(&value.to_le_bytes());
            data.extend(event);
        }
        self.memory
            .write(target, data.len() as u64)?
            .copy_from_slice(&data);
        Ok(ready.len() as u64)
    }
}

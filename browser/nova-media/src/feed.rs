//! Il file, a pezzi.

use std::collections::VecDeque;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use symphonia::core::io::MediaSource;

/// Oltre questi byte ancora da leggere si smette di scaricare, e sotto [`LOW`] si ricomincia.
const HIGH: u64 = 12 << 20;
const LOW: u64 = 4 << 20;
/// Byte conservati in tutto. Ciò che si è già letto resta solo per tornare indietro in fretta.
const KEPT: usize = 24 << 20;
/// Come [`KEPT`], se il sito non permette di riprendere un file da metà.
const LIMIT: usize = 64 << 20;
/// Se manca meno di così conviene attendere, invece di chiedere il file da un altro punto.
const NEAR: u64 = 256 << 10;

/// Chi sa chiedere il file.
pub trait Fetch: Send + Sync {
    /// Chiede il file da questo byte. Al ritorno i pezzi che arrivano cominciano da lì. `false` se non si può.
    fn restart(&self, from: u64) -> bool;
}

/// Ci sono abbastanza byte: chi li manda si fermi, e il pezzo rifiutato si richiederà.
#[derive(Debug, PartialEq, Eq)]
pub struct Full;

struct Part {
    start: u64,
    data: Vec<u8>,
}

impl Part {
    fn end(&self) -> u64 {
        self.start + self.data.len() as u64
    }
}

#[derive(Default)]
struct State {
    /// In ordine di arrivo: l'ultimo è quello che cresce.
    parts: VecDeque<Part>,
    size: Option<u64>,
    can_restart: bool,
    /// Il file è finito, oppure la rete si è chiusa: dopo l'ultimo pezzo non arriva altro.
    is_ended: bool,
    /// Chi manda è stato fermato da [`Full`].
    is_paused: bool,
    /// I pezzi in arrivo sono ancora quelli di prima di [`Fetch::restart`].
    is_restarting: bool,
    is_closed: bool,
    /// Dove legge chi decodifica.
    position: u64,
}

impl State {
    fn find(&self, position: u64) -> Option<&Part> {
        let has = |part: &&Part| (part.start..part.end()).contains(&position);
        self.parts.iter().find(has)
    }

    fn next(&self) -> u64 {
        self.parts.back().map_or(0, Part::end)
    }

    /// Lascia posto a un pezzo, togliendo prima ciò che è già stato letto. Dice quanto ne entra.
    fn make_room(&mut self, length: usize) -> usize {
        let total = |state: &Self| {
            state
                .parts
                .iter()
                .map(|part| part.data.len())
                .sum::<usize>()
        };
        let limit = if self.can_restart { KEPT } else { LIMIT };
        while total(self) + length > limit {
            let free = limit.saturating_sub(total(self));
            let position = self.position;
            let is_used = |part: &Part| (part.start..=part.end()).contains(&position);
            if let Some(old) = self
                .parts
                .iter()
                .take(self.parts.len().saturating_sub(1))
                .position(|part| !is_used(part))
            {
                self.parts.remove(old);
                continue;
            }
            // Nell'ultimo si può togliere solo l'inizio.
            let Some(part) = self.parts.back_mut() else {
                return free;
            };
            let read = position
                .saturating_sub(part.start)
                .min(part.data.len() as u64) as usize;
            let spare = read.saturating_sub(1 << 20);
            if spare == 0 {
                return free;
            }
            part.data.drain(..spare);
            part.start += spare as u64;
        }
        length
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    fetch: Box<dyn Fetch>,
}

/// Il file mentre arriva. Le copie sono lo stesso file.
#[derive(Clone)]
pub struct Feed(Arc<Shared>);

impl Feed {
    #[must_use]
    pub fn new(fetch: Box<dyn Fetch>) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::default(),
            changed: Condvar::new(),
            fetch,
        }))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_size(&self, size: u64) {
        self.lock().size = Some(size).filter(|size| *size > 0);
        self.0.changed.notify_all();
    }

    /// Se il sito permette di chiedere il file da un punto qualsiasi.
    pub fn set_can_restart(&self, can_restart: bool) {
        self.lock().can_restart = can_restart;
    }

    /// Aggiunge il pezzo successivo.
    ///
    /// # Errors
    ///
    /// [`Full`] se ce ne sono già abbastanza.
    pub fn push(&self, data: &[u8]) -> Result<(), Full> {
        let mut state = self.lock();
        if state.is_restarting || state.is_closed || data.is_empty() {
            return Ok(());
        }
        let ahead = state.next().saturating_sub(state.position);
        // Servo può dare tutto il resto del file in un pezzo solo, se lo ha già: se ne prende ciò che entra. Rifiutarlo
        // vorrebbe dire richiederlo uguale, per sempre.
        let taken = if state.can_restart && ahead >= HIGH {
            0
        } else {
            state.make_room(data.len())
        };
        if state.parts.is_empty() {
            state.parts.push_back(Part {
                start: 0,
                data: Vec::new(),
            });
        }
        if let Some(part) = state.parts.back_mut() {
            part.data.extend_from_slice(&data[..taken]);
        }
        let result = if taken == data.len() {
            Ok(())
        } else {
            // Se il file non si può riprendere, finisce qui.
            state.is_paused = state.can_restart;
            state.is_ended |= !state.can_restart;
            Err(Full)
        };
        self.0.changed.notify_all();
        result
    }

    /// Dopo l'ultimo pezzo non ne arrivano altri.
    pub fn end(&self) {
        let mut state = self.lock();
        if !state.is_restarting {
            state.is_ended = true;
        }
        self.0.changed.notify_all();
    }

    /// Nessuno legge più: chi attende riceve un errore.
    pub fn close(&self) {
        self.lock().is_closed = true;
        self.0.changed.notify_all();
    }

    /// Byte arrivati, su quelli del file.
    #[must_use]
    pub fn received(&self) -> (Vec<Range<u64>>, Option<u64>) {
        let state = self.lock();
        let mut parts: Vec<_> = state
            .parts
            .iter()
            .map(|part| part.start..part.end())
            .collect();
        parts.sort_by_key(|part| part.start);
        (parts, state.size)
    }

    /// Chiede il file da `from`.
    fn restart(&self, from: u64) -> io::Result<()> {
        {
            let mut state = self.lock();
            state.is_restarting = true;
            state.is_paused = false;
            state.is_ended = false;
            if state.next() != from || state.parts.is_empty() {
                // Un salto può tornare dove si era già: si tengono i pezzi, fino al limite.
                state.parts.retain(|part| !part.data.is_empty());
                state.parts.push_back(Part {
                    start: from,
                    data: Vec::new(),
                });
            }
        }
        let is_done = self.0.fetch.restart(from);
        let mut state = self.lock();
        state.is_restarting = false;
        if is_done {
            return Ok(());
        }
        state.is_ended = true;
        Err(io::Error::other(
            "il sito non permette di riprendere il file",
        ))
    }

    /// I primi byte, attendendoli. Meno, se il file è più corto.
    pub(crate) fn peek(&self, length: usize) -> Option<Vec<u8>> {
        let mut start = vec![0; length];
        let mut count = 0;
        while count < length {
            match self.read_at(count as u64, &mut start[count..]) {
                Ok(0) => break,
                Ok(more) => count += more,
                Err(_) => return None,
            }
        }
        start.truncate(count);
        Some(start)
    }

    /// Copia in `buffer` ciò che c'è da `position`, attendendo il primo byte.
    fn read_at(&self, position: u64, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let mut state = self.lock();
        state.position = position;
        loop {
            if state.is_closed {
                return Err(io::Error::other("lettura interrotta"));
            }
            if state.is_paused && state.can_restart && state.next().saturating_sub(position) < LOW {
                let next = state.next();
                drop(state);
                self.restart(next)?;
                state = self.lock();
                continue;
            }
            if let Some(part) = state.find(position) {
                let begin = (position - part.start) as usize;
                let length = buffer.len().min(part.data.len() - begin);
                buffer[..length].copy_from_slice(&part.data[begin..begin + length]);
                return Ok(length);
            }
            if state.size.is_some_and(|size| position >= size) {
                return Ok(0);
            }
            let next = state.next();
            let is_coming =
                (next..=next + NEAR).contains(&(position.max(next))) && position >= next;
            if !is_coming && state.can_restart {
                drop(state);
                self.restart(position)?;
                state = self.lock();
                continue;
            }
            if state.is_ended || position < next {
                return Ok(0);
            }
            state = self
                .0
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Un lettore del file, da dove si vuole.
pub(crate) struct Cursor {
    feed: Feed,
    position: u64,
    size: Option<u64>,
    can_restart: bool,
}

impl Cursor {
    /// Attende il primo byte: solo allora si sa quanto è lungo il file.
    pub(crate) fn new(feed: Feed) -> io::Result<Self> {
        feed.read_at(0, &mut [0])?;
        let (size, can_restart) = {
            let state = feed.lock();
            (state.size, state.can_restart)
        };
        Ok(Self {
            feed,
            position: 0,
            size,
            can_restart,
        })
    }
}

impl Read for Cursor {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let length = self.feed.read_at(self.position, buffer)?;
        self.position += length as u64;
        Ok(length)
    }
}

impl Seek for Cursor {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let position = match to {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
            SeekFrom::End(offset) => self.size.and_then(|size| size.checked_add_signed(offset)),
        };
        self.position = position.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

impl MediaSource for Cursor {
    fn is_seekable(&self) -> bool {
        self.can_restart && self.size.is_some()
    }

    fn byte_len(&self) -> Option<u64> {
        self.size
    }
}

//! Segnali tra un processo e quelli che ha avviato.
//!
//! Il kernel non conosce i segnali di Linux: ognuno è un contatore in una pagina condivisa tra i due, e un
//! evento avvisa chi lo riceve. Ogni campo ha un solo scrittore. Un processo può alterare solo la pagina sua e
//! di chi lo ha avviato: il contenuto non è affidabile, e al massimo produce segnali che poteva già inviare.

use core::array;

use nova_linux_abi::{Errno, PAGE};
use nova_rt::Rights;
use nova_rt::ipc::{Event, Handle};
use nova_rt::memory::{Mapping, SharedMemory};

pub(crate) const SIGNALS: usize = 64;

/// Segnali verso il processo avviato e verso chi lo ha avviato: un contatore generale, poi uno per segnale.
const DOWN: usize = 0;
const UP: usize = 512;
/// Insiemi di segnali: quelli che terminano subito il processo avviato, scritti da lui, poi quelli che
/// all'inizio ignora e blocca.
const FATAL: usize = 1024;
const IGNORED: usize = 1032;
const BLOCKED: usize = 1040;

/// Segnale `signal`, da 1 a 64, in un insieme.
pub(crate) const fn bit(signal: u64) -> u64 {
    1 << (signal - 1)
}

fn load_set(page: &Mapping, offset: usize) -> u64 {
    u64::from(page.load(offset)) | u64::from(page.load(offset + 4)) << 32
}

fn store_set(page: &Mapping, offset: usize, set: u64) {
    page.store(offset, set as u32);
    page.store(offset + 4, (set >> 32) as u32);
}

/// Un capo della pagina.
pub(crate) struct Link {
    page: Mapping,
    /// Evento dell'altro processo.
    other: Event,
    /// Dove questo processo scrive e legge.
    sends: usize,
    receives: usize,
    /// Contatori già letti.
    seen: [u32; SIGNALS + 1],
}

/// Handle che chi avvia un processo gli consegna, in quest'ordine: pagina, evento del nuovo processo ed evento
/// di chi lo avvia.
pub(crate) type Ends = [Handle; 3];

impl Link {
    /// Per un nuovo processo. `inbox` è l'evento di questo.
    pub(crate) fn new(inbox: &Event, ignored: u64, blocked: u64) -> Result<(Self, Ends), Errno> {
        // Il nuovo processo consegna copie del proprio evento a quelli che avvia; con quello di chi lo ha
        // avviato può solo segnalare.
        let own = Rights::WAIT | Rights::DUPLICATE | Rights::SIGNAL | Rights::TRANSFER;
        let no_memory = |_| Errno::NoMemory;
        let memory = SharedMemory::new(PAGE as usize).map_err(no_memory)?;
        let page = memory.map(true).map_err(no_memory)?;
        store_set(&page, IGNORED, ignored);
        store_set(&page, BLOCKED, blocked);
        let other = Event::new().map_err(no_memory)?;
        let copy = other.0.duplicate(own).map_err(no_memory)?;
        let inbox = inbox
            .0
            .duplicate(Rights::SIGNAL | Rights::TRANSFER)
            .map_err(no_memory)?;
        let link = Self {
            page,
            other,
            sends: DOWN,
            receives: UP,
            seen: [0; SIGNALS + 1],
        };
        Ok((link, [memory.0, copy, inbox]))
    }

    /// Nel processo avviato, con gli handle ricevuti: il collegamento, il proprio evento e gli insiemi di segnali
    /// ignorati e bloccati.
    pub(crate) fn receive([memory, inbox, other]: Ends) -> Option<(Self, Event, [u64; 2])> {
        let page = SharedMemory(memory).map(true).ok()?;
        if page.length() < PAGE as usize {
            return None;
        }
        let sets = [IGNORED, BLOCKED].map(|offset| load_set(&page, offset));
        let link = Self {
            page,
            other: Event(other),
            sends: UP,
            receives: DOWN,
            seen: [0; SIGNALS + 1],
        };
        Some((link, Event(inbox), sets))
    }

    /// `signal` va da 1 a 64.
    pub(crate) fn send(&self, signal: u64) {
        let base = self.sends;
        for offset in [base + 4 * signal as usize, base] {
            self.page
                .store(offset, self.page.load(offset).wrapping_add(1));
        }
        // L'altro processo potrebbe essere finito.
        let _ = self.other.signal();
    }

    /// Insieme dei segnali arrivati dall'ultima volta.
    pub(crate) fn take(&mut self) -> u64 {
        let count = self.page.load(self.receives);
        if count == self.seen[0] {
            return 0;
        }
        let now: [u32; SIGNALS + 1] =
            array::from_fn(|index| self.page.load(self.receives + 4 * index));
        let mut arrived = 0;
        for signal in 1..=SIGNALS {
            if now[signal] != self.seen[signal] {
                arrived |= bit(signal as u64);
            }
        }
        self.seen = now;
        // Un segnale scritto durante la lettura si vede la prossima volta.
        self.seen[0] = count;
        arrived
    }

    /// Comunica quali segnali terminano subito questo processo, anche se non chiama più il sistema.
    pub(crate) fn set_fatal(&self, set: u64) {
        store_set(&self.page, FATAL, set);
    }

    pub(crate) fn is_fatal(&self, signal: u64) -> bool {
        load_set(&self.page, FATAL) & bit(signal) != 0
    }
}

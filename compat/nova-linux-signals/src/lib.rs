//! Segnali tra un processo di un programma per Linux, quelli che ha avviato e il loro terminale.
//!
//! Il kernel non conosce i segnali di Linux: ognuno è un contatore in una pagina condivisa, e un evento avvisa chi lo
//! riceve. Ogni campo ha un solo scrittore. Un processo può alterare solo la pagina sua e di chi lo ha avviato: il
//! contenuto non è affidabile, e al massimo produce segnali che poteva già inviare.

#![no_std]
#![forbid(unsafe_code)]

use core::array;

use nova_rt::ipc::{Event, Handle};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::process::Process;
use nova_rt::{CallError, Rights};

pub const SIGNALS: usize = 64;
/// Il solo segnale che nessun programma può rifiutare o ricevere.
pub const KILL: u64 = 9;
/// Numero del primo processo. I successivi crescono.
pub const FIRST: u64 = 100;

const PAGE: usize = 4096;
/// Segnali verso il processo avviato, verso chi lo ha avviato e dal terminale: un contatore generale, poi uno per
/// segnale.
const DOWN: usize = 0;
const UP: usize = 512;
const TERMINAL: usize = 2048;
/// Insiemi di segnali: quelli che terminano subito il processo avviato, scritti da lui, poi quelli che
/// all'inizio ignora e blocca.
const FATAL: usize = 1024;
const IGNORED: usize = 1032;
const BLOCKED: usize = 1040;
/// Segnale che ha sospeso il processo avviato, o zero, nel byte più basso. Gli altri cambiano ogni volta.
const STATE: usize = 1048;
/// Segnale con cui il terminale ha fermato il processo avviato.
const ENDED_BY: usize = 2560;

/// Segnale `signal`, da 1 a 64, in un insieme.
#[must_use]
pub const fn bit(signal: u64) -> u64 {
    1 << (signal - 1)
}

fn load_set(page: &Mapping, offset: usize) -> u64 {
    u64::from(page.load(offset)) | u64::from(page.load(offset + 4)) << 32
}

fn store_set(page: &Mapping, offset: usize, set: u64) {
    page.store(offset, set as u32);
    page.store(offset + 4, (set >> 32) as u32);
}

fn count(page: &Mapping, section: usize, signal: u64) {
    for offset in [section + 4 * signal as usize, section] {
        page.store(offset, page.load(offset).wrapping_add(1));
    }
}

/// Contatori già letti di una parte della pagina.
struct Seen {
    section: usize,
    counts: [u32; SIGNALS + 1],
}

impl Seen {
    const fn new(section: usize) -> Self {
        Self {
            section,
            counts: [0; SIGNALS + 1],
        }
    }

    fn take(&mut self, page: &Mapping) -> u64 {
        let count = page.load(self.section);
        if count == self.counts[0] {
            return 0;
        }
        let now: [u32; SIGNALS + 1] = array::from_fn(|index| page.load(self.section + 4 * index));
        let mut arrived = 0;
        for signal in 1..=SIGNALS {
            if now[signal] != self.counts[signal] {
                arrived |= bit(signal as u64);
            }
        }
        self.counts = now;
        // Un segnale scritto durante la lettura si vede la prossima volta.
        self.counts[0] = count;
        arrived
    }
}

/// Un capo della pagina.
pub struct Link {
    page: Mapping,
    /// Evento dell'altro processo.
    other: Event,
    /// Dove questo processo scrive.
    sends: usize,
    /// Dove legge. Chi ha avviato l'altro non riceve nulla dal terminale.
    receives: [Option<Seen>; 2],
}

/// Handle che chi avvia un processo gli consegna, in quest'ordine: pagina, evento del nuovo processo ed evento
/// di chi lo avvia.
pub type Ends = [Handle; 3];

impl Link {
    /// Per un nuovo processo. `inbox` è l'evento di questo. L'ultimo valore serve al terminale.
    pub fn new(
        inbox: &Event,
        ignored: u64,
        blocked: u64,
    ) -> Result<(Self, Ends, [Handle; 2]), CallError> {
        // Il nuovo processo consegna copie del proprio evento a quelli che avvia; con quello di chi lo ha
        // avviato può solo segnalare.
        let own = Rights::WAIT | Rights::DUPLICATE | Rights::SIGNAL | Rights::TRANSFER;
        let only_signal = Rights::SIGNAL | Rights::TRANSFER;
        let memory = SharedMemory::new(PAGE)?;
        let page = memory.map(true)?;
        store_set(&page, IGNORED, ignored);
        store_set(&page, BLOCKED, blocked);
        let other = Event::new()?;
        let terminal = [
            memory
                .0
                .duplicate(Rights::READ | Rights::WRITE | Rights::TRANSFER)?,
            other.0.duplicate(only_signal)?,
        ];
        let copy = other.0.duplicate(own)?;
        let inbox = inbox.0.duplicate(only_signal)?;
        let link = Self {
            page,
            other,
            sends: DOWN,
            receives: [Some(Seen::new(UP)), None],
        };
        Ok((link, [memory.0, copy, inbox], terminal))
    }

    /// Nel processo avviato, con gli handle ricevuti: il collegamento, il proprio evento e gli insiemi di segnali
    /// ignorati e bloccati.
    #[must_use]
    pub fn receive([memory, inbox, other]: Ends) -> Option<(Self, Event, [u64; 2])> {
        let page = SharedMemory(memory).map(true).ok()?;
        if page.length() < PAGE {
            return None;
        }
        let sets = [IGNORED, BLOCKED].map(|offset| load_set(&page, offset));
        let link = Self {
            page,
            other: Event(other),
            sends: UP,
            receives: [DOWN, TERMINAL].map(|section| Some(Seen::new(section))),
        };
        Some((link, Event(inbox), sets))
    }

    /// `signal` va da 1 a 64.
    pub fn send(&self, signal: u64) {
        count(&self.page, self.sends, signal);
        // L'altro processo potrebbe essere finito.
        let _ = self.other.signal();
    }

    /// Insieme dei segnali arrivati dall'ultima volta.
    pub fn take(&mut self) -> u64 {
        let received = self.receives.iter_mut().flatten();
        received.fold(0, |set, seen| set | seen.take(&self.page))
    }

    /// Comunica quali segnali terminano subito questo processo, anche se non chiama più il sistema.
    pub fn set_fatal(&self, set: u64) {
        store_set(&self.page, FATAL, set);
    }

    #[must_use]
    pub fn is_fatal(&self, signal: u64) -> bool {
        load_set(&self.page, FATAL) & bit(signal) != 0
    }

    /// Avvisa chi ha avviato questo processo che un segnale lo ha sospeso, o che riprende.
    pub fn set_stopped(&self, signal: Option<u8>) {
        let changes = (self.page.load(STATE) >> 8).wrapping_add(1);
        let state = changes << 8 | u32::from(signal.unwrap_or(0));
        self.page.store(STATE, state);
        let _ = self.other.signal();
    }

    /// Un valore che cambia ogni volta, e il segnale che ha sospeso il processo avviato.
    #[must_use]
    pub fn stopped(&self) -> (u32, Option<u8>) {
        let state = self.page.load(STATE);
        (state, Some(state as u8).filter(|signal| *signal != 0))
    }

    /// Segnale con cui il terminale ha fermato il processo avviato.
    #[must_use]
    pub fn ended_by(&self) -> Option<u8> {
        let signal = self.page.load(ENDED_BY);
        (1..=SIGNALS as u32)
            .contains(&signal)
            .then_some(signal as u8)
    }
}

/// Un processo visto dal suo terminale.
pub struct Member {
    page: Mapping,
    event: Event,
    process: Process,
}

impl Member {
    /// `None` se gli handle non sono quelli di [`Link::new`].
    #[must_use]
    pub fn new([memory, event]: [Handle; 2], process: Process) -> Option<Self> {
        let page = SharedMemory(memory).map(true).ok()?;
        (page.length() >= PAGE).then_some(Self {
            page,
            event: Event(event),
            process,
        })
    }

    #[must_use]
    pub fn process(&self) -> &Process {
        &self.process
    }

    /// `signal` va da 1 a 64.
    pub fn send(&self, signal: u64) {
        // Vale anche se il programma non chiama più il sistema.
        if signal == KILL || load_set(&self.page, FATAL) & bit(signal) != 0 {
            self.page.store(ENDED_BY, signal as u32);
            let _ = self.process.stop();
        } else {
            count(&self.page, TERMINAL, signal);
            let _ = self.event.signal();
        }
    }
}

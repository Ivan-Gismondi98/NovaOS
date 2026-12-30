//! Thread del programma, attese e blocchi.
//!
//! Lo stato di [`crate::calls::Linux`] appartiene a tutto il processo: lo usa un thread alla volta, con il
//! blocco di questo modulo. Una chiamata che deve attendere lo lascia, attende e poi riprova da capo.

use alloc::rc::Rc;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::{Cell, OnceCell, RefCell};
use core::ptr;
use core::sync::atomic::{AtomicU32, Ordering};
use core::time::Duration;

use nova_linux_abi::Errno;
use nova_linux_signals::bit;
use nova_rt::ipc::{self, Handle, SHORT_WAIT, wait};
use nova_rt::thread;

use crate::disk::{Expected, Turn};
use crate::files::Open;
use crate::sockets::Waited;

/// Stato di un solo thread.
#[derive(Default)]
pub(crate) struct ThreadState {
    pub(crate) number: u64,
    pub(crate) signals: Rc<ThreadSignals>,
    /// Segnali bloccati prima della chiamata in corso, se li ha cambiati solo per la propria durata.
    pub(crate) saved: Option<u64>,
    /// Stack per le funzioni che ricevono segnali: inizio, zero e dimensione, tutti zero se manca.
    pub(crate) stack: [u64; 3],
    /// Alla fine del thread va azzerato, e chi lo attende risvegliato.
    pub(crate) clear: u64,
    /// Base di `fs`, con cui il programma raggiunge i dati del thread.
    pub(crate) data: u64,
    pub(crate) progress: Progress,
    /// Ciò che la chiamata in corso ha già chiesto al servizio dei file.
    pub(crate) turn: Turn,
    /// Il programma riprende da un punto qualsiasi, dove usa anche i registri che una chiamata può cambiare.
    pub(crate) is_exact: bool,
    /// Scadenza già indicata al kernel, vedere `Linux::arm`.
    pub(crate) armed: Option<Option<Duration>>,
}

/// Segnali di un solo thread. Li usano anche gli altri, sempre con il blocco.
#[derive(Default)]
pub(crate) struct ThreadSignals {
    pub(crate) number: Cell<u64>,
    /// Insieme di quelli che ha chiesto di non ricevere.
    pub(crate) blocked: Cell<u64>,
    /// Arrivati per questo thread e non ancora ricevuti.
    pub(crate) pending: Cell<u64>,
    /// Quelli che sta attendendo senza una funzione.
    pub(crate) wanted: Cell<u64>,
    /// File che la chiamata in corso sta attendendo. Servono solo a riconoscerli.
    pub(crate) watched: RefCell<Vec<*const Open>>,
    /// Interrompe le attese di questo thread.
    alarm: OnceCell<Rc<ipc::Event>>,
}

impl ThreadState {
    /// Come [`Futexes::wait`], in memoria che vedono anche altri processi: chi risveglia può essere uno di loro, quindi
    /// se ne occupa il kernel.
    pub(crate) fn wait_shared(
        &mut self,
        address: u64,
        value: u32,
        is_equal: bool,
        deadline: Option<Duration>,
    ) -> Result<Option<Pause>, Errno> {
        /// Poi controlla se sono arrivati segnali. Chi risveglia cambia prima il valore, quindi non può sfuggire.
        const LONGEST: Duration = Duration::from_millis(100);
        let flag = match &self.progress.flag {
            None if !is_equal => return Err(Errno::TryAgain),
            Some(flag) if !is_equal || flag.load(Ordering::Acquire) == WOKEN => return Ok(None),
            _ if is_past(deadline) => return Err(Errno::TimedOut),
            Some(flag) => Arc::clone(flag),
            None => Arc::new(AtomicU32::new(0)),
        };
        self.progress.flag = Some(Arc::clone(&flag));
        let mut pause = Pause::new(Event::Shared(address, value, flag), deadline);
        pause.limit(nova_rt::now() + LONGEST);
        Ok(Some(pause))
    }
}

impl ThreadSignals {
    pub(crate) fn new(number: u64, blocked: u64) -> Rc<Self> {
        Rc::new(Self {
            number: Cell::new(number),
            blocked: Cell::new(blocked),
            ..Self::default()
        })
    }

    pub(crate) fn accepts(&self, signal: u64) -> bool {
        (!self.blocked.get() | self.wanted.get()) & bit(signal) != 0
    }

    /// L'evento da aggiungere a un'attesa, se il sistema può crearlo.
    pub(crate) fn alarm(&self) -> Option<Rc<ipc::Event>> {
        if self.alarm.get().is_none() {
            let _ = self.alarm.set(Rc::new(ipc::Event::new().ok()?));
        }
        self.alarm.get().map(Rc::clone)
    }

    fn ring(&self) {
        if let Some(alarm) = self.alarm.get() {
            let _ = alarm.signal();
        }
    }
}

/// Ciò che la chiamata in corso ha già fatto prima di attendere.
#[derive(Default)]
pub(crate) struct Progress {
    /// Byte trasferiti.
    pub(crate) done: u64,
    /// Scadenza, dall'avvio del sistema: assente finché non è stata calcolata, poi forse senza limite.
    pub(crate) deadline: Option<Option<Duration>>,
    flag: Option<Arc<AtomicU32>>,
}

impl Progress {
    /// Scadenza della chiamata, calcolata solo la prima volta.
    pub(crate) fn deadline(
        &mut self,
        timeout: impl FnOnce() -> Result<Option<Duration>, Errno>,
    ) -> Result<Option<Duration>, Errno> {
        if let Some(deadline) = self.deadline {
            return Ok(deadline);
        }
        // Un'attesa troppo lunga da rappresentare non ha una fine.
        let deadline = timeout()?.and_then(|timeout| nova_rt::now().checked_add(timeout));
        self.deadline = Some(deadline);
        Ok(deadline)
    }
}

pub(crate) fn is_past(deadline: Option<Duration>) -> bool {
    deadline.is_some_and(|deadline| nova_rt::now() >= deadline)
}

/// Che cosa può far riprendere una chiamata.
pub(crate) enum Event {
    /// Solo la scadenza.
    Nothing,
    /// Flussi con dati o spazio, secondo gli eventi di `poll`, e novità dalla rete. Vedere `Files::pause`.
    Files(Vec<(Rc<Open>, u16)>, Vec<Waited>),
    Handles(Vec<Handle>),
    Flag(Arc<AtomicU32>),
    /// Un indirizzo in comune con altri processi, finché contiene il valore. Alla fine segnala.
    Shared(u64, u32, Arc<AtomicU32>),
    /// La fine di un nuovo processo rappresentato da un altro thread.
    Join(u32),
    /// Una risposta del servizio dei file. Come su Linux, un segnale non la interrompe.
    Disk(Expected),
}

pub(crate) struct Pause {
    pub(crate) event: Event,
    deadline: Option<Duration>,
    /// Eventi che la fanno finire prima, per i segnali.
    pub(crate) alarms: [Option<Rc<ipc::Event>>; 2],
    /// Come [`Self::alarms`], per i processi avviati.
    pub(crate) children: Vec<Handle>,
    /// Vedere [`ThreadSignals::watched`].
    pub(crate) files: Vec<*const Open>,
}

/// Cambia ogni volta che finisce la parte di un nuovo processo.
static JOINS: AtomicU32 = AtomicU32::new(0);

impl Pause {
    pub(crate) fn new(event: Event, deadline: Option<Duration>) -> Self {
        Self {
            event,
            deadline,
            alarms: [None, None],
            children: Vec::new(),
            files: Vec::new(),
        }
    }

    /// Anticipa la fine.
    pub(crate) fn limit(&mut self, deadline: Duration) {
        self.deadline = Some(self.deadline.map_or(deadline, |old| old.min(deadline)));
    }

    /// Gli oggetti da attendere non sono troppi per il kernel.
    pub(crate) fn fits(&self) -> bool {
        let count = match &self.event {
            // Ogni flusso ne ha al massimo due.
            Event::Files(files, others) => {
                2 * files.len() + others.iter().flat_map(Waited::handles).flatten().count()
            }
            Event::Handles(handles) => handles.len(),
            _ => 0,
        };
        count + self.alarms.len() + self.children.len() <= SHORT_WAIT
    }

    pub(crate) fn join() -> Self {
        Self::new(Event::Join(JOINS.load(Ordering::Acquire)), None)
    }

    /// Va chiamata senza il blocco. Può finire anche senza motivo.
    pub(crate) fn wait(&self) {
        let rest = self.rest();
        match &self.event {
            Event::Nothing => self.wait_all([]),
            Event::Files(files, others) => {
                let handles = files
                    .iter()
                    .flat_map(|(open, wanted)| open.handles(*wanted));
                let others = others.iter().flat_map(Waited::handles).flatten();
                self.wait_all(handles.flatten().chain(others));
            }
            Event::Handles(handles) => self.wait_all(handles),
            Event::Flag(flag) => drop(thread::wait(flag, 0, rest)),
            Event::Shared(address, value, flag) => {
                // SAFETY: l'indirizzo era giusto. Se il programma lo ha appena tolto, il kernel risponde con un errore:
                // legge lui, qui non lo si usa.
                let word = unsafe {
                    AtomicU32::from_ptr(ptr::with_exposed_provenance_mut(*address as usize))
                };
                if thread::wait(word, *value, rest).is_ok() {
                    flag.store(WOKEN, Ordering::Release);
                }
            }
            Event::Disk(expected) => {
                let channel = expected.channel.iter().map(|channel| &channel.0);
                self.wait_all(channel.chain([&expected.waker.0]));
            }
            Event::Join(seen) => drop(thread::wait(&JOINS, *seen, rest)),
        }
    }

    fn rest(&self) -> Option<Duration> {
        self.deadline
            .map(|deadline| deadline.saturating_sub(nova_rt::now()))
    }

    fn wait_all<'a>(&'a self, others: impl IntoIterator<Item = &'a Handle>) {
        let alarms = self.alarms.iter().flatten().map(|alarm| &alarm.0);
        let mut handles: Vec<_> = alarms.chain(&self.children).chain(others).collect();
        // Chi ne ha di più limita la durata, vedere `Linux::listen`.
        handles.truncate(SHORT_WAIT);
        if handles.is_empty() {
            let _ = nova_rt::sleep(self.rest().unwrap_or(Duration::MAX));
        } else {
            let _ = wait(&handles, self.rest());
        }
    }
}

/// Risveglia chi attende [`Pause::join`].
pub(crate) fn announce_join() {
    JOINS.fetch_add(1, Ordering::Release);
    thread::wake(&JOINS);
}

/// Blocco che lascia riposare chi attende.
pub(crate) struct Lock(AtomicU32);

const FREE: u32 = 0;
const TAKEN: u32 = 1;
/// Preso, e qualcuno potrebbe attenderlo.
const WANTED: u32 = 2;
/// Controlli prima di riposare.
const SPINS: u32 = 50;

impl Lock {
    pub(crate) const fn new() -> Self {
        Self(AtomicU32::new(FREE))
    }

    pub(crate) fn lock(&self) {
        let quick = self
            .0
            .compare_exchange(FREE, TAKEN, Ordering::Acquire, Ordering::Relaxed);
        if quick.is_err() {
            // Una chiamata dura quasi sempre meno di un'attesa.
            for _ in 0..SPINS {
                if self.0.load(Ordering::Relaxed) == FREE
                    && self
                        .0
                        .compare_exchange(FREE, TAKEN, Ordering::Acquire, Ordering::Relaxed)
                        .is_ok()
                {
                    return;
                }
                core::hint::spin_loop();
            }
            while self.0.swap(WANTED, Ordering::Acquire) != FREE {
                let _ = thread::wait(&self.0, WANTED, None);
            }
        }
    }

    /// Solo dopo [`Self::lock`].
    pub(crate) fn unlock(&self) {
        if self.0.swap(FREE, Ordering::Release) == WANTED {
            thread::wake_one(&self.0);
        }
    }
}

struct Waiter {
    address: u64,
    bits: u32,
    flag: Arc<AtomicU32>,
    thread: Rc<ThreadSignals>,
    /// Il thread non attende `flag` ma il proprio evento.
    uses_alarm: bool,
}

/// Valori di [`Waiter::flag`] oltre a zero: attesa finita, oppure da ricominciare.
const WOKEN: u32 = 1;
const AGAIN: u32 = 2;

impl Waiter {
    fn finish(&self) {
        self.flag.store(WOKEN, Ordering::Release);
        if self.uses_alarm {
            self.thread.ring();
        } else {
            thread::wake(&self.flag);
        }
    }
}

/// Attese su un indirizzo, con cui le librerie C realizzano i propri blocchi.
#[derive(Default)]
pub(crate) struct Futexes(Vec<Waiter>);

impl Futexes {
    /// Inizia o prosegue un'attesa. Se deve durare ancora restituisce la pausa.
    /// `is_equal` è vero se l'indirizzo contiene ancora il valore atteso.
    pub(crate) fn wait(
        &mut self,
        thread: &mut ThreadState,
        address: u64,
        bits: u32,
        is_equal: bool,
        deadline: Option<Duration>,
    ) -> Result<Option<Pause>, Errno> {
        let progress = &mut thread.progress;
        let flag = match &progress.flag {
            Some(flag) if flag.load(Ordering::Acquire) == WOKEN => return Ok(None),
            Some(flag) if is_past(deadline) => {
                self.0.retain(|waiter| !Arc::ptr_eq(&waiter.flag, flag));
                return Err(Errno::TimedOut);
            }
            Some(flag) => {
                flag.store(0, Ordering::Relaxed);
                Arc::clone(flag)
            }
            None if !is_equal => return Err(Errno::TryAgain),
            None if is_past(deadline) => return Err(Errno::TimedOut),
            None => {
                let flag = Arc::new(AtomicU32::new(0));
                self.0.push(Waiter {
                    address,
                    bits,
                    flag: Arc::clone(&flag),
                    thread: Rc::clone(&thread.signals),
                    uses_alarm: false,
                });
                progress.flag = Some(Arc::clone(&flag));
                flag
            }
        };
        Ok(Some(Pause::new(Event::Flag(flag), deadline)))
    }

    /// Rinuncia all'attesa in corso, se è di questo modulo.
    pub(crate) fn cancel(&mut self, progress: &Progress) {
        if let Some(flag) = &progress.flag {
            self.0.retain(|waiter| !Arc::ptr_eq(&waiter.flag, flag));
        }
    }

    /// Il thread attende il proprio evento, oppure solo la fine dell'attesa.
    pub(crate) fn use_alarm(&mut self, thread: &Rc<ThreadSignals>, uses_alarm: bool) {
        for waiter in &mut self.0 {
            if Rc::ptr_eq(&waiter.thread, thread) {
                waiter.uses_alarm = uses_alarm;
            }
        }
    }

    /// Fa controllare di nuovo a un thread se deve ancora attendere.
    pub(crate) fn notify(&self, thread: &Rc<ThreadSignals>) {
        thread.ring();
        for waiter in &self.0 {
            if Rc::ptr_eq(&waiter.thread, thread) && !waiter.uses_alarm {
                waiter.flag.store(AGAIN, Ordering::Release);
                thread::wake(&waiter.flag);
            }
        }
    }

    /// Come [`Self::notify`], per chi attende uno di questi file, o tutti: chi attende un indirizzo prosegue.
    pub(crate) fn notify_files(
        &self,
        threads: &[Rc<ThreadSignals>],
        files: Option<&[*const Open]>,
    ) {
        for thread in threads {
            let is_here = |waiter: &Waiter| Rc::ptr_eq(&waiter.thread, thread);
            let waits = files.is_none_or(|files| {
                let watched = thread.watched.borrow();
                watched.iter().any(|file| files.contains(file))
            });
            if waits && !self.0.iter().any(is_here) {
                thread.ring();
            }
        }
    }

    /// Risveglia al massimo `count` attese, dalla più vecchia, e ne restituisce il numero.
    pub(crate) fn wake(&mut self, address: u64, count: u64, bits: u32) -> u64 {
        let mut woken = 0;
        self.0.retain(|waiter| {
            let is_chosen = woken < count && waiter.address == address && waiter.bits & bits != 0;
            if is_chosen {
                woken += 1;
                waiter.finish();
            }
            !is_chosen
        });
        woken
    }

    /// Sposta al massimo `count` attese su un altro indirizzo.
    pub(crate) fn move_to(&mut self, address: u64, count: u64, target: u64) -> u64 {
        let mut moved = 0;
        for waiter in &mut self.0 {
            if moved < count && waiter.address == address {
                waiter.address = target;
                moved += 1;
            }
        }
        moved
    }
}

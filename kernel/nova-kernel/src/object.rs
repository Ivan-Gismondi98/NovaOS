//! Oggetti del kernel che un programma può usare tramite un handle.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use nova_abi::Rights;

use crate::channel::Endpoint;
use crate::device::{Control, Device};
use crate::memory::ContiguousPages;
use crate::process::Process;
use crate::wait::Waiters;

pub(crate) type Capability = nova_capability::Capability<Object>;

#[derive(Clone)]
pub(crate) enum Object {
    Event(Arc<Event>),
    Endpoint(Arc<Endpoint>),
    Process(Arc<Process>),
    Program(Arc<Program>),
    Device(Arc<Device>),
    Control(Arc<Control>),
    Memory(Arc<SharedMemory>),
    Thread(Arc<ThreadEnd>),
}

impl Object {
    /// Diritti dell'handle consegnato a chi crea l'oggetto.
    pub(crate) fn initial_rights(&self) -> Rights {
        let common = Rights::TRANSFER | Rights::WAIT;
        match self {
            Self::Event(_) => common | Rights::DUPLICATE | Rights::SIGNAL,
            // Ogni capo di un canale ha un solo possessore: quando lo chiude, l'altro lo sa.
            Self::Endpoint(_) => common | Rights::SEND | Rights::RECEIVE,
            Self::Process(_) => common | Rights::DUPLICATE | Rights::STOP,
            Self::Program(_) => Rights::TRANSFER | Rights::DUPLICATE | Rights::START,
            Self::Device(_) => {
                Rights::TRANSFER | Rights::DUPLICATE | Rights::OPEN | Rights::USE_MEMORY
            }
            Self::Memory(_) => Rights::TRANSFER | Rights::DUPLICATE | Rights::READ | Rights::WRITE,
            // Serve solo al processo del thread.
            Self::Thread(_) => Rights::WAIT,
            // L'uso è esclusivo e non si può passare ad altri.
            Self::Control(_) => Rights::NONE,
        }
    }

    pub(crate) fn waiters(&self) -> &Waiters {
        static NOBODY: Waiters = Waiters::new();
        match self {
            Self::Event(event) => &event.waiters,
            Self::Endpoint(endpoint) => endpoint.waiters(),
            Self::Process(process) => process.waiters(),
            Self::Thread(thread) => &thread.waiters,
            Self::Program(_) | Self::Device(_) | Self::Control(_) | Self::Memory(_) => &NOBODY,
        }
    }

    /// Indica se un'attesa può finire. Se l'oggetto è un evento, ne consuma il segnale.
    pub(crate) fn take_ready(&self) -> bool {
        match self {
            Self::Event(event) => event.signaled.swap(false, Ordering::SeqCst),
            Self::Endpoint(endpoint) => endpoint.has_news(),
            Self::Process(process) => process.has_ended(),
            Self::Thread(thread) => thread.ended.load(Ordering::SeqCst),
            Self::Program(_) | Self::Device(_) | Self::Control(_) | Self::Memory(_) => false,
        }
    }
}

/// Programma che si può avviare. Il contenuto non cambia: chi ha il diritto di avviarlo non può
/// modificarlo.
pub(crate) struct Program {
    pub(crate) file: Vec<u8>,
}

/// Fine di un thread di un programma, che gli altri suoi thread possono attendere.
pub(crate) struct ThreadEnd {
    ended: AtomicBool,
    waiters: Waiters,
    _charge: Charge,
}

impl ThreadEnd {
    pub(crate) fn new(charge: Charge) -> Arc<Self> {
        Arc::new(Self {
            ended: AtomicBool::new(false),
            waiters: Waiters::new(),
            _charge: charge,
        })
    }

    pub(crate) fn set(&self) {
        self.ended.store(true, Ordering::SeqCst);
        self.waiters.wake_all();
    }
}

/// Memoria che più processi e dispositivi possono usare insieme.
pub(crate) struct SharedMemory {
    pub(crate) pages: ContiguousPages,
    _charge: Charge,
}

impl SharedMemory {
    pub(crate) fn new(pages: ContiguousPages, charge: Charge) -> Arc<Self> {
        Arc::new(Self {
            pages,
            _charge: charge,
        })
    }
}

/// Oggetti creati da un processo e non ancora eliminati, ovunque siano gli handle. Il limite
/// impedisce a un programma di esaurire la memoria del kernel.
pub(crate) struct Account(AtomicUsize);

const MAX_OBJECTS: usize = 64;

/// Somma di tutti i processi, per le prove.
static OBJECTS: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn live_objects() -> usize {
    OBJECTS.load(Ordering::Relaxed)
}

impl Account {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self(AtomicUsize::new(0)))
    }

    pub(crate) fn charge(self: &Arc<Self>) -> Option<Charge> {
        self.0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                (count < MAX_OBJECTS).then_some(count + 1)
            })
            .ok()?;
        OBJECTS.fetch_add(1, Ordering::Relaxed);
        Some(Charge(Arc::clone(self)))
    }
}

/// Posto occupato da un oggetto, liberato insieme a esso.
pub(crate) struct Charge(Arc<Account>);

impl Drop for Charge {
    fn drop(&mut self) {
        self.0.0.fetch_sub(1, Ordering::Relaxed);
        OBJECTS.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(crate) struct Event {
    signaled: AtomicBool,
    waiters: Waiters,
    _charge: Charge,
}

impl Event {
    pub(crate) fn new(charge: Charge) -> Arc<Self> {
        Arc::new(Self {
            signaled: AtomicBool::new(false),
            waiters: Waiters::new(),
            _charge: charge,
        })
    }

    pub(crate) fn signal(&self) {
        self.signaled.store(true, Ordering::SeqCst);
        self.waiters.wake_all();
    }
}

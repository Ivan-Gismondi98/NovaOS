//! Oggetti del kernel che un programma può usare tramite un handle.

use alloc::borrow::Cow;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use core::time::Duration;

use nova_abi::{CONTIGUOUS_MEMORY, MEMORY_BLOCK, Rights};
use nova_hal::Lock;
use nova_memory::Budget;

use crate::channel::Endpoint;
use crate::device::{Control, Device};
use crate::memory::{ContiguousPages, MemoryError, Reserved, SparsePages};
use crate::pipe::{Reader, Writer};
use crate::process::Process;
use crate::queue::{Sender, Taker};
use crate::wait::{AddressWaiters, Waiters, wait_for};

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
    Reader(Arc<Reader>),
    Writer(Arc<Writer>),
    Taker(Arc<Taker>),
    Sender(Arc<Sender>),
    Pages(Arc<SharedPages>),
    /// L'intero computer: permette di sapere quante risorse sono in uso e di correggere la data.
    Machine,
}

impl Object {
    /// Diritti dell'handle consegnato a chi crea l'oggetto.
    pub(crate) fn initial_rights(&self) -> Rights {
        let common = Rights::TRANSFER | Rights::WAIT;
        match self {
            Self::Event(_) => common | Rights::DUPLICATE | Rights::SIGNAL,
            // Ogni capo di un canale ha un solo possessore: quando lo chiude, l'altro lo sa.
            Self::Endpoint(_) => common | Rights::SEND | Rights::RECEIVE,
            Self::Process(_) => common | Rights::DUPLICATE | Rights::STOP | Rights::READ,
            Self::Program(_) => Rights::TRANSFER | Rights::DUPLICATE | Rights::START,
            Self::Device(_) => common | Rights::DUPLICATE | Rights::OPEN | Rights::USE_MEMORY,
            Self::Memory(_) | Self::Pages(_) => {
                Rights::TRANSFER | Rights::DUPLICATE | Rights::READ | Rights::WRITE
            }
            Self::Reader(_) | Self::Taker(_) => common | Rights::DUPLICATE | Rights::RECEIVE,
            Self::Writer(_) | Self::Sender(_) => common | Rights::DUPLICATE | Rights::SEND,
            Self::Machine => {
                Rights::TRANSFER | Rights::DUPLICATE | Rights::READ | Rights::WRITE | Rights::FOCUS
            }
            // Serve solo al processo del thread.
            Self::Thread(_) => Rights::WAIT,
            // L'uso è esclusivo e non si può passare ad altri.
            Self::Control(_) => Rights::NONE,
        }
    }

    /// Vero se lo può avere anche un processo chiuso da [`nova_abi::Call::Confine`].
    pub(crate) fn is_open_to_confined(&self) -> bool {
        match self {
            Self::Event(_)
            | Self::Thread(_)
            | Self::Reader(_)
            | Self::Writer(_)
            | Self::Taker(_)
            | Self::Sender(_)
            | Self::Pages(_) => true,
            Self::Endpoint(_)
            | Self::Process(_)
            | Self::Program(_)
            | Self::Device(_)
            | Self::Control(_)
            | Self::Memory(_)
            | Self::Machine => false,
        }
    }

    pub(crate) fn waiters(&self) -> &Waiters {
        static NOBODY: Waiters = Waiters::new();
        match self {
            Self::Event(event) => &event.waiters,
            Self::Endpoint(endpoint) => endpoint.waiters(),
            Self::Process(process) => process.waiters(),
            Self::Thread(thread) => &thread.waiters,
            Self::Reader(reader) => reader.waiters(),
            Self::Writer(writer) => writer.waiters(),
            Self::Taker(taker) => taker.waiters(),
            Self::Sender(sender) => sender.waiters(),
            Self::Device(device) => device.waiters(),
            Self::Program(_)
            | Self::Control(_)
            | Self::Memory(_)
            | Self::Pages(_)
            | Self::Machine => &NOBODY,
        }
    }

    /// Indica se un'attesa può finire. Se l'oggetto è un evento, ne consuma il segnale.
    pub(crate) fn take_ready(&self) -> bool {
        match self {
            Self::Event(event) => event.take(),
            Self::Endpoint(endpoint) => endpoint.has_news(),
            Self::Process(process) => process.has_ended(),
            Self::Thread(thread) => thread.ended.load(Ordering::SeqCst),
            Self::Reader(reader) => reader.is_ready(),
            Self::Writer(writer) => writer.is_ready(),
            Self::Taker(taker) => taker.is_ready(),
            Self::Sender(sender) => sender.is_ready(),
            Self::Device(device) => device.is_leaving(),
            Self::Program(_)
            | Self::Control(_)
            | Self::Memory(_)
            | Self::Pages(_)
            | Self::Machine => false,
        }
    }
}

/// Programma che si può avviare. Il contenuto non cambia: chi ha il diritto di avviarlo non può
/// modificarlo.
pub(crate) struct Program {
    file: Cow<'static, [u8]>,
    /// Assente per i programmi caricati all'avvio.
    _owner: Option<(Charge, ContentCharge, Reserved)>,
}

impl Program {
    /// Programma caricato all'avvio, che resta nella memoria preparata dal loader.
    pub(crate) fn from_boot(file: &'static [u8]) -> Arc<Self> {
        Arc::new(Self {
            file: Cow::Borrowed(file),
            _owner: None,
        })
    }

    /// Programma creato da un processo, a cui contano le pagine.
    pub(crate) fn new(
        file: Vec<u8>,
        charge: Charge,
        content: ContentCharge,
        pages: Reserved,
    ) -> Arc<Self> {
        Arc::new(Self {
            file: Cow::Owned(file),
            _owner: Some((charge, content, pages)),
        })
    }

    pub(crate) fn file(&self) -> &[u8] {
        &self.file
    }
}

/// Memoria del kernel occupata da contenuti dei programmi, diversi dai messaggi. Un limite comune
/// protegge lo heap, che è di 64 MiB.
pub(crate) struct ContentCharge(usize);

const MAX_CONTENT: usize = 32 * 1024 * 1024;

static CONTENT_BYTES: AtomicUsize = AtomicUsize::new(0);

impl ContentCharge {
    pub(crate) fn take(bytes: usize) -> Option<Self> {
        CONTENT_BYTES
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                used.checked_add(bytes)
                    .filter(|total| *total <= MAX_CONTENT)
            })
            .ok()?;
        Some(Self(bytes))
    }
}

impl Drop for ContentCharge {
    fn drop(&mut self) {
        CONTENT_BYTES.fetch_sub(self.0, Ordering::Relaxed);
    }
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
    /// Almeno uno. Quando sono più di uno occupano [`MEMORY_BLOCK`] byte ciascuno, tranne l'ultimo.
    blocks: Vec<ContiguousPages>,
    _charge: Charge,
}

impl SharedMemory {
    /// Memoria azzerata. `length` è un multiplo di una pagina, diverso da zero.
    pub(crate) fn new(
        length: u64,
        budget: &Arc<Budget>,
        charge: Charge,
    ) -> Result<Arc<Self>, MemoryError> {
        // Quella piccola è tutta contigua: un dispositivo la usa con un solo indirizzo.
        let size = if length <= CONTIGUOUS_MEMORY {
            length
        } else {
            MEMORY_BLOCK
        };
        let blocks = (0..length)
            .step_by(size as usize)
            .map(|start| ContiguousPages::new(size.min(length - start), budget))
            .collect::<Result<_, _>>()?;
        Ok(Arc::new(Self {
            blocks,
            _charge: charge,
        }))
    }

    pub(crate) fn blocks(&self) -> &[ContiguousPages] {
        &self.blocks
    }

    pub(crate) fn length(&self) -> u64 {
        self.blocks.iter().map(ContiguousPages::length).sum()
    }
}

/// Memoria che più processi usano insieme, a indirizzi scelti da loro. Ogni pagina si occupa al primo uso.
pub(crate) struct SharedPages {
    pub(crate) content: SparsePages,
    /// Thread di ogni processo in attesa su un suo valore. Per loro conta la posizione, non l'indirizzo.
    pub(crate) addresses: AddressWaiters,
    /// Ne ha un riferimento ogni parte che si può modificare, in qualsiasi processo. Assente da quando il contenuto non
    /// cambia più.
    writer: Lock<Option<ContentWriter>>,
    _charge: Charge,
}

/// Permesso di modificare [`SharedPages`], finché esiste.
pub(crate) type ContentWriter = Arc<()>;

impl SharedPages {
    pub(crate) fn new(budget: Arc<Budget>, charge: Charge) -> Arc<Self> {
        Arc::new(Self {
            content: SparsePages::new(budget),
            addresses: AddressWaiters::new(),
            writer: Lock::new(Some(Arc::new(()))),
            _charge: charge,
        })
    }

    pub(crate) fn writer(&self) -> Option<ContentWriter> {
        self.writer.lock().clone()
    }

    /// Da qui in poi nessuno può più modificarne il contenuto. Falso se qualcuno può ancora.
    pub(crate) fn seal(&self) -> bool {
        let mut writer = self.writer.lock();
        // Una copia nasce solo da qui, con il blocco, o da una parte che ne ha già una.
        writer
            .take_if(|writer| Arc::strong_count(writer) == 1)
            .is_some()
            || writer.is_none()
    }
}

/// Oggetti creati da un processo e non ancora eliminati, ovunque siano gli handle. Il limite
/// impedisce a un programma di esaurire la memoria del kernel.
pub(crate) struct Account {
    count: AtomicUsize,
    limit: usize,
}

/// Somma di tutti i processi, per le prove.
static OBJECTS: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn live_objects() -> usize {
    OBJECTS.load(Ordering::Relaxed)
}

impl Account {
    pub(crate) fn new() -> Arc<Self> {
        const MAX_OBJECTS: usize = 256;
        Self::with_limit(MAX_OBJECTS)
    }

    pub(crate) fn with_limit(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            count: AtomicUsize::new(0),
            limit,
        })
    }

    pub(crate) fn charge(self: &Arc<Self>) -> Option<Charge> {
        self.count
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                (count < self.limit).then_some(count + 1)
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
        self.0.count.fetch_sub(1, Ordering::Relaxed);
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

    /// Attende il segnale e lo consuma, oppure la fine del tempo.
    pub(crate) fn wait(&self, timeout: Option<Duration>) {
        let _ = wait_for(&[&self.waiters], timeout, || self.take().then_some(()));
    }

    /// Se è segnalato, smette di esserlo.
    pub(crate) fn take(&self) -> bool {
        self.signaled.swap(false, Ordering::SeqCst)
    }
}

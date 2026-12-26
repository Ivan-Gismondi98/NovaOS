//! Flussi di byte tra processi.
//!
//! A differenza di un canale, un flusso non trasporta capability: i suoi capi si possono quindi
//! duplicare senza che le code si contengano a vicenda.

use alloc::collections::VecDeque;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};

use nova_hal::Lock;

use crate::memory::Reserved;
use crate::object::{Charge, ContentCharge};
use crate::wait::Waiters;

/// Byte che un flusso conserva finché nessuno li legge.
pub(crate) const CAPACITY: usize = 16 * 1024;

struct Pipe {
    data: Lock<VecDeque<u8>>,
    writer: Side,
    reader: Side,
    _charge: Charge,
    _content: ContentCharge,
    _pages: Reserved,
}

struct Side {
    closed: AtomicBool,
    waiters: Waiters,
}

impl Side {
    const fn new() -> Self {
        Self {
            closed: AtomicBool::new(false),
            waiters: Waiters::new(),
        }
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    fn close(&self, peer: &Self) {
        self.closed.store(true, Ordering::SeqCst);
        peer.waiters.wake_all();
    }
}

/// Capo da cui si legge. Si chiude quando scompaiono tutti i suoi handle.
pub(crate) struct Reader(Arc<Pipe>);

/// Capo in cui si scrive. Si chiude quando scompaiono tutti i suoi handle.
pub(crate) struct Writer(Arc<Pipe>);

/// L'altro capo è chiuso.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Closed;

/// Crea un flusso. `None` indica che la memoria non basta. `pages` sono quelle occupate da
/// [`CAPACITY`].
pub(crate) fn create(charge: Charge, pages: Reserved) -> Option<(Arc<Reader>, Arc<Writer>)> {
    let content = ContentCharge::take(CAPACITY)?;
    let mut data = VecDeque::new();
    data.try_reserve_exact(CAPACITY).ok()?;
    let pipe = Arc::new(Pipe {
        data: Lock::new(data),
        writer: Side::new(),
        reader: Side::new(),
        _charge: charge,
        _content: content,
        _pages: pages,
    });
    Some((Arc::new(Reader(Arc::clone(&pipe))), Arc::new(Writer(pipe))))
}

impl Reader {
    pub(crate) fn waiters(&self) -> &Waiters {
        &self.0.reader.waiters
    }

    /// Indica se una lettura finirebbe subito.
    pub(crate) fn is_ready(&self) -> bool {
        self.0.writer.is_closed() || !self.0.data.lock().is_empty()
    }

    /// Prende i primi byte e ne restituisce il numero, zero se per ora non ce ne sono.
    pub(crate) fn read(&self, target: &mut [u8]) -> Result<usize, Closed> {
        // Prima la chiusura: dopo, i byte scritti sono già tutti presenti.
        let closed = self.0.writer.is_closed();
        let mut data = self.0.data.lock();
        let count = target.len().min(data.len());
        for (byte, source) in target.iter_mut().zip(data.drain(..count)) {
            *byte = source;
        }
        drop(data);
        if count > 0 {
            self.0.writer.waiters.wake_all();
        } else if closed {
            return Err(Closed);
        }
        Ok(count)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.reader.close(&self.0.writer);
    }
}

impl Writer {
    pub(crate) fn waiters(&self) -> &Waiters {
        &self.0.writer.waiters
    }

    /// Indica se una scrittura finirebbe subito.
    pub(crate) fn is_ready(&self) -> bool {
        self.0.reader.is_closed() || self.0.data.lock().len() < CAPACITY
    }

    /// Aggiunge i byte che trovano posto e ne restituisce il numero.
    pub(crate) fn write(&self, source: &[u8]) -> Result<usize, Closed> {
        if self.0.reader.is_closed() {
            return Err(Closed);
        }
        let mut data = self.0.data.lock();
        let count = source.len().min(CAPACITY - data.len());
        data.extend(&source[..count]);
        drop(data);
        if count > 0 {
            self.0.reader.waiters.wake_all();
        }
        Ok(count)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.0.writer.close(&self.0.reader);
    }
}

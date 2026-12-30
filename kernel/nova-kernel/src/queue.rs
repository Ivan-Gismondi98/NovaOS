//! Code di pacchetti: byte con i loro confini e, se servono, handle.
//!
//! I capi si possono duplicare, come quelli di un flusso, e il primo che legge prende il pacchetto. Perché una coda
//! non finisca mai dentro sé stessa, un capo che riceve viaggia solo se i suoi pacchetti non ne contengono altri, e
//! solo in una coda i cui capi non stanno viaggiando a loro volta.

use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use nova_abi::{MAX_RECORD, MAX_RECORDS, QUEUE_CAPACITY};
use nova_hal::Lock;

use crate::memory::Reserved;
use crate::object::{Capability, Charge, ContentCharge, Object};
use crate::wait::Waiters;

/// Ciò che un programma ha inviato in una volta.
pub(crate) struct Record {
    pub(crate) note: Vec<u8>,
    pub(crate) data: Vec<u8>,
    /// Byte di `data` già letti.
    start: usize,
    pub(crate) capabilities: Vec<Capability>,
    /// Memoria del kernel occupata, contata a chi ha inviato.
    _content: ContentCharge,
    _pages: Reserved,
}

impl Record {
    pub(crate) fn new(
        note: Vec<u8>,
        data: Vec<u8>,
        content: ContentCharge,
        pages: Reserved,
    ) -> Self {
        Self {
            note,
            data,
            start: 0,
            capabilities: Vec::new(),
            _content: content,
            _pages: pages,
        }
    }

    pub(crate) fn rest(&self) -> &[u8] {
        &self.data[self.start..]
    }
}

struct Content {
    records: VecDeque<Record>,
    bytes: usize,
}

struct Queue {
    content: Lock<Content>,
    /// Capi per ricevere, di altre code, dentro questa.
    carried: AtomicUsize,
    /// Quante volte un capo per ricevere da questa è in viaggio.
    travelling: AtomicUsize,
    sender: Side,
    taker: Side,
    _charge: Charge,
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
}

/// Capo da cui si prendono i pacchetti. Si chiude quando scompaiono tutti i suoi handle.
pub(crate) struct Taker(Arc<Queue>);

/// Capo in cui si inviano. Si chiude quando scompaiono tutti i suoi handle.
pub(crate) struct Sender(Arc<Queue>);

/// Rende atomici il controllo dei cicli e l'invio di altri capi. Si prende prima dei blocchi delle code.
static TRANSFERS: Lock<()> = Lock::new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SendError {
    /// Nessuno può più ricevere.
    Closed,
    /// Per ora manca il posto, oppure le code in viaggio non permettono questi handle.
    Full,
}

/// Risultato di [`Taker::take_with`].
pub(crate) enum Taken<T> {
    Value(T),
    Empty,
    Closed,
}

pub(crate) fn create(charge: Charge) -> (Arc<Taker>, Arc<Sender>) {
    let queue = Arc::new(Queue {
        content: Lock::new(Content {
            records: VecDeque::new(),
            bytes: 0,
        }),
        carried: AtomicUsize::new(0),
        travelling: AtomicUsize::new(0),
        sender: Side::new(),
        taker: Side::new(),
        _charge: charge,
    });
    (Arc::new(Taker(Arc::clone(&queue))), Arc::new(Sender(queue)))
}

/// Indica se un oggetto può viaggiare in un pacchetto.
pub(crate) fn can_travel(object: &Object) -> bool {
    match object {
        Object::Event(_)
        | Object::Memory(_)
        | Object::Pages(_)
        | Object::Reader(_)
        | Object::Writer(_)
        | Object::Taker(_)
        | Object::Sender(_) => true,
        // Un canale ha regole proprie, vedere `channel`. Gli altri oggetti potrebbero contenere a loro volta degli
        // handle, oppure appartengono a un solo processo.
        Object::Endpoint(_)
        | Object::Process(_)
        | Object::Program(_)
        | Object::Device(_)
        | Object::Control(_)
        | Object::Thread(_)
        | Object::Machine => false,
    }
}

fn takers(capabilities: &[Capability]) -> impl Iterator<Item = &Arc<Queue>> {
    (capabilities.iter()).filter_map(|capability| match capability.object() {
        Object::Taker(taker) => Some(&taker.0),
        _ => None,
    })
}

impl Queue {
    fn has_room(&self, length: usize) -> bool {
        let content = self.content.lock();
        content.records.len() < MAX_RECORDS && content.bytes + length <= QUEUE_CAPACITY
    }

    /// Segna che i capi non sono più dentro questa coda.
    fn release(&self, capabilities: &[Capability]) {
        for queue in takers(capabilities) {
            queue.travelling.fetch_sub(1, Ordering::SeqCst);
            self.carried.fetch_sub(1, Ordering::SeqCst);
            // Chi non poteva inviarle altri capi può riprovare.
            queue.sender.waiters.wake_all();
        }
    }
}

impl Sender {
    pub(crate) fn waiters(&self) -> &Waiters {
        &self.0.sender.waiters
    }

    /// Indica se conviene inviare: c'è posto per qualunque pacchetto, oppure nessuno riceve più.
    pub(crate) fn is_ready(&self) -> bool {
        self.0.taker.is_closed() || self.0.has_room(MAX_RECORD)
    }

    /// Controlla se un pacchetto entrerebbe, prima di prepararlo. Un altro può occupare il posto nel frattempo.
    pub(crate) fn check_room(&self, length: usize) -> Result<(), SendError> {
        if self.0.taker.is_closed() {
            return Err(SendError::Closed);
        }
        self.0.has_room(length).then_some(()).ok_or(SendError::Full)
    }

    /// Aggiunge un pacchetto. In caso di errore lo restituisce.
    pub(crate) fn send(&self, record: Record) -> Result<(), (SendError, Record)> {
        let has_takers = takers(&record.capabilities).next().is_some();
        let transfers = has_takers.then(|| TRANSFERS.lock());
        if has_takers {
            let is_free = |queue: &Arc<Queue>| {
                !Arc::ptr_eq(queue, &self.0) && queue.carried.load(Ordering::SeqCst) == 0
            };
            if self.0.travelling.load(Ordering::SeqCst) != 0
                || !takers(&record.capabilities).all(is_free)
            {
                return Err((SendError::Full, record));
            }
        }
        let mut content = self.0.content.lock();
        // Con il blocco: chi chiude svuota la coda dopo averlo segnalato, e troverà anche questo pacchetto.
        let error = if self.0.taker.is_closed() {
            Some(SendError::Closed)
        } else if content.records.len() >= MAX_RECORDS
            || content.bytes + record.data.len() > QUEUE_CAPACITY
            || content.records.try_reserve(1).is_err()
        {
            Some(SendError::Full)
        } else {
            None
        };
        if let Some(error) = error {
            return Err((error, record));
        }
        for queue in takers(&record.capabilities) {
            queue.travelling.fetch_add(1, Ordering::SeqCst);
            self.0.carried.fetch_add(1, Ordering::SeqCst);
        }
        content.bytes += record.data.len();
        content.records.push_back(record);
        drop(content);
        drop(transfers);
        self.0.taker.waiters.wake_all();
        Ok(())
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        self.0.sender.closed.store(true, Ordering::SeqCst);
        self.0.taker.waiters.wake_all();
    }
}

impl Taker {
    pub(crate) fn waiters(&self) -> &Waiters {
        &self.0.taker.waiters
    }

    /// Indica se una richiesta finirebbe subito.
    pub(crate) fn is_ready(&self) -> bool {
        self.0.sender.is_closed() || !self.0.content.lock().records.is_empty()
    }

    /// Mostra a `read` il primo pacchetto, che resta al suo posto. `read` non deve usare altre code.
    pub(crate) fn peek<T>(&self, read: impl FnOnce(&Record) -> T) -> Taken<T> {
        // Prima la chiusura: dopo, i pacchetti inviati sono già tutti presenti.
        let closed = self.0.sender.is_closed();
        match self.0.content.lock().records.front() {
            Some(record) => Taken::Value(read(record)),
            None if closed => Taken::Closed,
            None => Taken::Empty,
        }
    }

    /// Prende il primo pacchetto se `accepts` lo permette. Con `limit` ne prende al massimo quei byte: se ne restano
    /// altri il pacchetto rimane in coda, ma nota e capability passano a chi legge i primi.
    pub(crate) fn take<E>(
        &self,
        limit: Option<usize>,
        accepts: impl FnOnce(&Record) -> Result<(), E>,
    ) -> Taken<Result<Portion, E>> {
        let closed = self.0.sender.is_closed();
        let mut content = self.0.content.lock();
        let Some(first) = content.records.front_mut() else {
            return if closed { Taken::Closed } else { Taken::Empty };
        };
        if let Err(error) = accepts(first) {
            return Taken::Value(Err(error));
        }
        let part = limit.filter(|limit| *limit < first.rest().len());
        let portion = if let Some(limit) = part {
            let mut data = Vec::new();
            if data.try_reserve_exact(limit).is_err() {
                return Taken::Empty;
            }
            data.extend_from_slice(&first.rest()[..limit]);
            first.start += limit;
            let portion = Portion {
                note: mem::take(&mut first.note),
                data,
                start: 0,
                capabilities: mem::take(&mut first.capabilities),
                record: None,
            };
            content.bytes -= limit;
            portion
        } else {
            let Some(mut record) = content.records.pop_front() else {
                return Taken::Empty;
            };
            content.bytes -= record.rest().len();
            Portion {
                note: mem::take(&mut record.note),
                data: mem::take(&mut record.data),
                start: record.start,
                capabilities: mem::take(&mut record.capabilities),
                record: Some(record),
            }
        };
        drop(content);
        self.0.release(&portion.capabilities);
        self.0.sender.waiters.wake_all();
        Taken::Value(Ok(portion))
    }
}

/// Ciò che arriva a chi riceve.
pub(crate) struct Portion {
    pub(crate) note: Vec<u8>,
    data: Vec<u8>,
    start: usize,
    pub(crate) capabilities: Vec<Capability>,
    /// Conta la memoria finché il contenuto non è stato copiato.
    #[expect(dead_code, reason = "tiene in vita i conteggi")]
    record: Option<Record>,
}

impl Portion {
    pub(crate) fn data(&self) -> &[u8] {
        &self.data[self.start..]
    }
}

impl Drop for Taker {
    fn drop(&mut self) {
        self.0.taker.closed.store(true, Ordering::SeqCst);
        let mut content = self.0.content.lock();
        let records = mem::take(&mut content.records);
        content.bytes = 0;
        drop(content);
        for record in &records {
            self.0.release(&record.capabilities);
        }
        self.0.sender.waiters.wake_all();
        // Senza blocchi: eliminare i capi di altre code le chiude. Quelle non ne contengono altri.
        drop(records);
    }
}

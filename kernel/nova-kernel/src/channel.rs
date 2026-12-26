//! Canali: scambio di messaggi tra due capi.
//!
//! Ogni capo ha una coda limitata di messaggi in arrivo. Chi invia a una coda piena attende, così
//! un destinatario lento rallenta chi gli scrive invece di riempire la memoria.
//!
//! Un messaggio può contenere capability, anche il capo di un altro canale. Due regole evitano che
//! canali chiusi uno dentro l'altro restino in memoria per sempre o blocchino il kernel: nessun
//! capo può finire, nemmeno indirettamente, in una coda che raggiunge lui stesso; l'eliminazione
//! dei messaggi con capability avviene in un thread di servizio, senza ricorsione.

use alloc::collections::VecDeque;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::mem;
use core::sync::atomic::{AtomicUsize, Ordering};

use nova_abi::{MAX_DATA, MAX_HANDLES};
use nova_hal::Lock;

use crate::deferred;
use crate::object::{Capability, Charge, Object};
use crate::wait::Waiters;

const MAX_MESSAGES: usize = 8;
/// Memoria che tutti i messaggi in attesa possono occupare, su uno heap di 64 MiB.
const MAX_QUEUED_BYTES: usize = 16 * 1024 * 1024;
/// Livelli percorsi per cercare un ciclo quando si scrive in una coda che è a sua volta in viaggio.
const MAX_NESTING: usize = 8;

static QUEUED_BYTES: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn queued_bytes() -> usize {
    QUEUED_BYTES.load(Ordering::Relaxed)
}

pub(crate) struct Message {
    pub(crate) sender: u64,
    pub(crate) protocol: u32,
    pub(crate) kind: u32,
    data: Vec<u8>,
    pub(crate) capabilities: Vec<Capability>,
    /// Memoria contata in [`QUEUED_BYTES`].
    size: usize,
}

impl Message {
    /// Crea un messaggio con dati ancora a zero. `None` indica che la memoria non basta.
    pub(crate) fn new(sender: u64, protocol: u32, kind: u32, length: usize) -> Option<Self> {
        assert!(length <= MAX_DATA, "messaggio troppo lungo");
        let size = size_of::<Self>() + length + MAX_HANDLES * size_of::<Capability>();
        QUEUED_BYTES
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |bytes| {
                (bytes + size <= MAX_QUEUED_BYTES).then_some(bytes + size)
            })
            .ok()?;
        let mut message = Self {
            sender,
            protocol,
            kind,
            data: Vec::new(),
            capabilities: Vec::new(),
            size,
        };
        message.data.try_reserve_exact(length).ok()?;
        message.data.resize(length, 0);
        message.capabilities.try_reserve_exact(MAX_HANDLES).ok()?;
        Some(message)
    }

    pub(crate) fn data(&self) -> &[u8] {
        &self.data
    }

    pub(crate) fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    fn endpoints(&self) -> impl Iterator<Item = &Arc<Endpoint>> {
        self.capabilities
            .iter()
            .filter_map(|capability| match capability.object() {
                Object::Endpoint(endpoint) => Some(endpoint),
                _ => None,
            })
    }
}

impl Drop for Message {
    fn drop(&mut self) {
        QUEUED_BYTES.fetch_sub(self.size, Ordering::Relaxed);
    }
}

struct Side {
    incoming: VecDeque<Message>,
    open: bool,
    /// Coda in cui questo capo è in viaggio.
    inside: Option<(Weak<Shared>, usize)>,
}

struct Shared {
    sides: [Lock<Side>; 2],
    /// Thread interessati a ciò che accade a ciascun capo.
    waiters: [Waiters; 2],
    _charge: Charge,
}

/// Capo di un canale. Eliminarlo chiude il canale per l'altro.
pub(crate) struct Endpoint {
    shared: Arc<Shared>,
    side: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SendError {
    /// L'altro capo è chiuso.
    Closed,
    /// La coda è piena.
    Full,
    /// Il messaggio contiene un capo che raggiungerebbe sé stesso, o troppi canali annidati.
    Cycle,
}

pub(crate) enum Received {
    Message(Message),
    Empty,
    Closed,
    /// Il primo messaggio, che resta in coda, richiede più spazio: byte e handle.
    TooLarge(usize, usize),
}

/// Rende atomici il controllo dei cicli e l'invio di capi. Si prende prima dei blocchi dei capi.
static TRANSFERS: Lock<()> = Lock::new(());

impl Endpoint {
    /// Crea un canale. `None` indica che la memoria non basta.
    pub(crate) fn pair(charge: Charge) -> Option<[Arc<Self>; 2]> {
        let side = || {
            let mut incoming = VecDeque::new();
            incoming.try_reserve_exact(MAX_MESSAGES).ok()?;
            Some(Lock::new(Side {
                incoming,
                open: true,
                inside: None,
            }))
        };
        let shared = Arc::new(Shared {
            sides: [side()?, side()?],
            waiters: [const { Waiters::new() }; 2],
            _charge: charge,
        });
        Some([0, 1].map(|side| {
            Arc::new(Self {
                shared: Arc::clone(&shared),
                side,
            })
        }))
    }

    fn peer(&self) -> usize {
        1 - self.side
    }

    pub(crate) fn waiters(&self) -> &Waiters {
        &self.shared.waiters[self.side]
    }

    /// Indica se una ricezione finirebbe subito.
    pub(crate) fn has_news(&self) -> bool {
        // Prima l'altro capo: se si chiude dopo, i suoi messaggi sono già in coda.
        let closed = !self.shared.sides[self.peer()].lock().open;
        closed || !self.shared.sides[self.side].lock().incoming.is_empty()
    }

    /// Indica se c'è posto per un messaggio. Un altro thread di chi possiede questo capo può
    /// occuparlo prima dell'invio.
    pub(crate) fn has_room(&self) -> Result<bool, SendError> {
        let peer = self.shared.sides[self.peer()].lock();
        if !peer.open {
            return Err(SendError::Closed);
        }
        Ok(peer.incoming.len() < MAX_MESSAGES)
    }

    /// Mette in coda un messaggio. In caso di errore lo restituisce.
    pub(crate) fn send(&self, message: Message) -> Result<(), (SendError, Message)> {
        let transfers = message.endpoints().next().map(|_| TRANSFERS.lock());
        if transfers.is_some() {
            if message.endpoints().any(|endpoint| self.leads_to(endpoint)) {
                return Err((SendError::Cycle, message));
            }
            for endpoint in message.endpoints() {
                endpoint.set_inside(Some((Arc::downgrade(&self.shared), self.peer())));
            }
        }
        let mut peer = self.shared.sides[self.peer()].lock();
        let error = if !peer.open {
            Some(SendError::Closed)
        } else if peer.incoming.len() >= MAX_MESSAGES {
            Some(SendError::Full)
        } else {
            None
        };
        if let Some(error) = error {
            drop(peer);
            for endpoint in message.endpoints() {
                endpoint.set_inside(None);
            }
            return Err((error, message));
        }
        peer.incoming.push_back(message);
        drop(peer);
        drop(transfers);
        self.shared.waiters[self.peer()].wake_all();
        Ok(())
    }

    /// Indica se la coda di destinazione si trova, anche indirettamente, dentro quelle di
    /// `endpoint`: un ciclo che nessuno potrebbe più raggiungere. Una catena troppo lunga conta
    /// come un ciclo.
    fn leads_to(&self, endpoint: &Endpoint) -> bool {
        let mut shared = Arc::clone(&self.shared);
        let mut side = self.peer();
        for _ in 0..MAX_NESTING {
            if Arc::ptr_eq(&shared, &endpoint.shared) && side == endpoint.side {
                return true;
            }
            let container = shared.sides[side].lock().inside.clone();
            let Some((container, container_side)) = container else {
                return false;
            };
            let Some(container) = container.upgrade() else {
                return false;
            };
            (shared, side) = (container, container_side);
        }
        true
    }

    fn set_inside(&self, container: Option<(Weak<Shared>, usize)>) {
        let previous = mem::replace(&mut self.shared.sides[self.side].lock().inside, container);
        drop(previous);
    }

    /// Prende il primo messaggio, se entra nello spazio indicato.
    pub(crate) fn receive(&self, length: usize, capabilities: usize) -> Received {
        let closed = !self.shared.sides[self.peer()].lock().open;
        let mut side = self.shared.sides[self.side].lock();
        let Some(first) = side.incoming.front() else {
            return if closed {
                Received::Closed
            } else {
                Received::Empty
            };
        };
        let needed = (first.data.len(), first.capabilities.len());
        if needed.0 > length || needed.1 > capabilities {
            return Received::TooLarge(needed.0, needed.1);
        }
        let message = side.incoming.pop_front();
        drop(side);
        let Some(message) = message else {
            return Received::Empty;
        };
        for endpoint in message.endpoints() {
            endpoint.set_inside(None);
        }
        self.shared.waiters[self.peer()].wake_all();
        Received::Message(message)
    }
}

/// Code di capi chiusi con dentro capability da eliminare.
static ABANDONED: Lock<Vec<VecDeque<Message>>> = Lock::new(Vec::new());

fn drop_abandoned(_: usize) {
    loop {
        let queue = ABANDONED.lock().pop();
        match queue {
            Some(queue) => drop(queue),
            None => return,
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        let mut side = self.shared.sides[self.side].lock();
        side.open = false;
        let queue = mem::take(&mut side.incoming);
        drop(side);
        self.shared.waiters[self.peer()].wake_all();

        if queue.iter().all(|message| message.capabilities.is_empty()) {
            return;
        }
        // Eliminare qui le capability potrebbe chiudere altri capi, e così via.
        ABANDONED.lock().push(queue);
        // Se la coda dei lavori è piena, ne contiene altri: anche questa verrà svuotata con loro
        // oppure alla prossima chiusura.
        let _ = deferred::push(deferred::Work {
            run: drop_abandoned,
            argument: 0,
        });
    }
}

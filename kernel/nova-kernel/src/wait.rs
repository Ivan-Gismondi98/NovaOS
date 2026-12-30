//! Attese su più oggetti, con scadenza.

use core::sync::atomic::{AtomicU64, Ordering, fence};
use core::time::Duration;

use crate::threads::{self, MAX_THREADS};
use crate::time;

/// Thread in attesa di un oggetto, un bit ciascuno. Un risveglio può essere di troppo ma non può
/// mancare: chi attende si registra prima di controllare la condizione, chi la cambia la modifica
/// prima di risvegliare.
pub(crate) struct Waiters([AtomicU64; MAX_THREADS / 64]);

impl Waiters {
    pub(crate) const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; MAX_THREADS / 64])
    }

    fn add(&self, slot: usize) {
        self.0[slot / 64].fetch_or(1 << (slot % 64), Ordering::SeqCst);
    }

    fn remove(&self, slot: usize) {
        self.0[slot / 64].fetch_and(!(1 << (slot % 64)), Ordering::SeqCst);
    }

    pub(crate) fn wake_all(&self) {
        for (index, word) in self.0.iter().enumerate() {
            let mut slots = word.swap(0, Ordering::SeqCst);
            while slots != 0 {
                threads::unpark_slot(index * 64 + slots.trailing_zeros() as usize);
                slots &= slots - 1;
            }
        }
    }
}

/// Indirizzo atteso da ogni thread. Diventa [`WOKEN`] quando il risveglio tocca a lui.
static ADDRESSES: [AtomicU64; MAX_THREADS] = [const { AtomicU64::new(WOKEN) }; MAX_THREADS];
/// Non è un indirizzo valido per un'attesa: non è multiplo di 4.
const WOKEN: u64 = 1;

const ADDRESS_GROUPS: usize = 16;

/// Thread di un processo in attesa a un indirizzo, divisi secondo l'indirizzo.
pub(crate) struct AddressWaiters([Waiters; ADDRESS_GROUPS]);

impl AddressWaiters {
    pub(crate) const fn new() -> Self {
        Self([const { Waiters::new() }; ADDRESS_GROUPS])
    }

    fn group(&self, address: u64) -> &Waiters {
        // Le strutture vicine non devono finire tutte nello stesso gruppo.
        &self.0[(address >> 2 ^ address >> 6) as usize % ADDRESS_GROUPS]
    }

    /// Attende [`Self::wake`] sullo stesso indirizzo, multiplo di 4, o che `check` restituisca un valore.
    pub(crate) fn wait<T>(
        &self,
        address: u64,
        timeout: Option<Duration>,
        mut check: impl FnMut() -> Option<T>,
    ) -> Result<Option<T>, WaitError> {
        let own = &ADDRESSES[threads::current().slot()];
        // Prima di leggere il valore: chi lo cambia lo fa prima di cercare chi attende.
        own.store(address, Ordering::SeqCst);
        let result = wait_for(&[self.group(address)], timeout, || {
            let is_woken = || own.load(Ordering::SeqCst) == WOKEN;
            check().map(Some).or_else(|| is_woken().then_some(None))
        });
        // Un risveglio arrivato insieme alla scadenza non va perso: chi lo ha chiesto conta su questo thread.
        if own.swap(WOKEN, Ordering::SeqCst) == WOKEN && matches!(result, Err(WaitError::TimedOut))
        {
            return Ok(None);
        }
        result
    }

    /// Risveglia al massimo `limit` thread in attesa all'indirizzo, e ne restituisce il numero.
    pub(crate) fn wake(&self, address: u64, limit: usize) -> usize {
        // Il programma può aver cambiato il valore con una scrittura che questo processore non ha ancora reso
        // visibile agli altri.
        fence(Ordering::SeqCst);
        let mut left = limit;
        for (index, word) in self.group(address).0.iter().enumerate() {
            let mut slots = word.load(Ordering::SeqCst);
            while slots != 0 && left > 0 {
                let slot = index * 64 + slots.trailing_zeros() as usize;
                slots &= slots - 1;
                let chosen = ADDRESSES[slot].compare_exchange(
                    address,
                    WOKEN,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                );
                if chosen.is_ok() {
                    left -= 1;
                    threads::unpark_slot(slot);
                }
            }
        }
        limit - left
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WaitError {
    TimedOut,
    /// Il programma del thread corrente deve terminare.
    Stopped,
    /// Nessun timer disponibile.
    Busy,
}

/// Attende che `check` restituisca un valore. La ricontrolla dopo ogni risveglio di uno degli
/// oggetti. Senza `timeout` attende per sempre, con zero controlla una volta sola.
pub(crate) fn wait_for<T>(
    objects: &[&Waiters],
    timeout: Option<Duration>,
    mut check: impl FnMut() -> Option<T>,
) -> Result<T, WaitError> {
    let thread = threads::current();
    // L'orologio è lento da leggere: chi trova subito ciò che attende non lo usa.
    let mut end = None;
    let mut timer = None;
    let result = loop {
        for object in objects {
            object.add(thread.slot());
        }
        if let Some(value) = check() {
            break Ok(value);
        }
        if threads::is_program_stopping() {
            break Err(WaitError::Stopped);
        }
        if let Some(timeout) = timeout {
            let left = match (timeout, end) {
                (Duration::ZERO, _) => Duration::ZERO,
                (_, Some(end)) => Duration::saturating_sub(end, time::now()),
                (_, None) => {
                    end = Some(time::now().saturating_add(timeout));
                    timeout
                }
            };
            if left.is_zero() {
                break Err(WaitError::TimedOut);
            }
            if timer.is_none() {
                match time::wake_after(left, thread) {
                    Ok(id) => timer = Some(id),
                    Err(_) => break Err(WaitError::Busy),
                }
            }
        }
        threads::park();
    };
    for object in objects {
        object.remove(thread.slot());
    }
    if let Some(timer) = timer {
        time::cancel(timer);
    }
    result
}

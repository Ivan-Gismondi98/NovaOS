//! Attese tra thread.
//!
//! A differenza di [`Lock`], qui chi attende lascia il processore. Per questo non si possono usare
//! durante un interrupt né mentre si tiene un [`Lock`].

use alloc::collections::VecDeque;
use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::time::Duration;

use nova_hal::Lock;
use nova_scheduler::ThreadId;

use crate::{threads, time};

/// Contatore di permessi. Chi attende viene servito in ordine di arrivo.
pub(crate) struct Semaphore(Lock<State>);

struct State {
    permits: usize,
    waiting: VecDeque<ThreadId>,
}

impl Semaphore {
    pub(crate) const fn new(permits: usize) -> Self {
        Self(Lock::new(State {
            permits,
            waiting: VecDeque::new(),
        }))
    }

    /// Prende un permesso, attendendo se non ce ne sono.
    pub(crate) fn acquire(&self) {
        if let Some(current) = self.take_or_wait() {
            while self.is_waiting(current) {
                threads::park();
            }
        }
    }

    /// Come [`Self::acquire`], ma rinuncia dopo il tempo indicato e restituisce falso.
    pub(crate) fn acquire_timeout(&self, limit: Duration) -> bool {
        let end = time::now() + limit;
        let Some(current) = self.take_or_wait() else {
            return true;
        };
        // Senza timer disponibili nessuno interromperebbe l'attesa: si rinuncia subito.
        let timer = time::wake_after(limit, current).ok();
        while timer.is_some() && self.is_waiting(current) && time::now() < end {
            threads::park();
        }
        if let Some(timer) = timer {
            time::cancel(timer);
        }
        // Il permesso può essere arrivato all'ultimo momento: decide l'elenco.
        let mut state = self.0.lock();
        match state.waiting.iter().position(|id| *id == current) {
            Some(position) => {
                state.waiting.remove(position);
                false
            }
            None => true,
        }
    }

    /// Restituisce un permesso: lo riceve direttamente il primo in attesa, se c'è.
    pub(crate) fn release(&self) {
        let mut state = self.0.lock();
        let first = state.waiting.pop_front();
        if first.is_none() {
            state.permits += 1;
        }
        drop(state);
        if let Some(thread) = first {
            threads::unpark(thread);
        }
    }

    /// Prende un permesso oppure si mette in attesa e restituisce il thread corrente.
    fn take_or_wait(&self) -> Option<ThreadId> {
        let current = threads::current();
        let mut state = self.0.lock();
        if state.permits > 0 {
            state.permits -= 1;
            return None;
        }
        state.waiting.push_back(current);
        Some(current)
    }

    fn is_waiting(&self, thread: ThreadId) -> bool {
        self.0.lock().waiting.contains(&thread)
    }
}

/// Dato usato da un thread alla volta, anche a lungo.
pub(crate) struct Mutex<T> {
    turn: Semaphore,
    value: UnsafeCell<T>,
}

// SAFETY: il valore si raggiunge solo tramite `MutexGuard`, che esiste uno alla volta.
unsafe impl<T: Send> Sync for Mutex<T> {}

impl<T: Default> Default for Mutex<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> Mutex<T> {
    pub(crate) const fn new(value: T) -> Self {
        Self {
            turn: Semaphore::new(1),
            value: UnsafeCell::new(value),
        }
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, T> {
        self.turn.acquire();
        MutexGuard(self)
    }
}

pub(crate) struct MutexGuard<'a, T>(&'a Mutex<T>);

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: finché esiste questo valore nessun altro ha il permesso.
        unsafe { &*self.0.value.get() }
    }
}

impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: come sopra, e il riferimento esclusivo a `self` impedisce altri accessi.
        unsafe { &mut *self.0.value.get() }
    }
}

impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        self.0.turn.release();
    }
}

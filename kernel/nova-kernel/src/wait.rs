//! Attese su più oggetti, con scadenza.

use core::sync::atomic::{AtomicU64, Ordering};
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

//! Timer in attesa, in numero limitato.
//!
//! La capienza è fissa perché la coda si legge durante un interrupt, dove non si può allocare.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

/// Identifica un timer. Dopo la scadenza o l'annullamento non indica più nulla, neanche se il suo
/// posto viene riutilizzato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerId {
    slot: usize,
    sequence: u64,
}

#[derive(Clone, Copy)]
struct Timer<T> {
    deadline: u64,
    /// Ordine di inserimento: a parità di scadenza prevale il più vecchio.
    sequence: u64,
    value: T,
}

pub struct TimerQueue<T, const N: usize> {
    timers: [Option<Timer<T>>; N],
    next_sequence: u64,
}

impl<T: Copy, const N: usize> TimerQueue<T, N> {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            timers: [None; N],
            next_sequence: 0,
        }
    }

    pub fn insert(&mut self, deadline: u64, value: T) -> Result<TimerId, Full> {
        let slot = self.timers.iter().position(Option::is_none).ok_or(Full)?;
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        self.timers[slot] = Some(Timer {
            deadline,
            sequence,
            value,
        });
        Ok(TimerId { slot, sequence })
    }

    /// Annulla un timer. Restituisce il suo valore se non era già scaduto o annullato.
    pub fn cancel(&mut self, id: TimerId) -> Option<T> {
        self.timers
            .get_mut(id.slot)?
            .take_if(|timer| timer.sequence == id.sequence)
            .map(|timer| timer.value)
    }

    #[must_use]
    pub fn next_deadline(&self) -> Option<u64> {
        self.timers
            .iter()
            .flatten()
            .map(|timer| timer.deadline)
            .min()
    }

    /// Estrae il primo timer scaduto, in ordine di scadenza.
    pub fn pop_expired(&mut self, now: u64) -> Option<T> {
        self.timers
            .iter_mut()
            .filter(|timer| timer.as_ref().is_some_and(|timer| timer.deadline <= now))
            .min_by_key(|timer| timer.as_ref().map(|timer| (timer.deadline, timer.sequence)))?
            .take()
            .map(|timer| timer.value)
    }
}

impl<T: Copy, const N: usize> Default for TimerQueue<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timers_expire_in_order() {
        let mut queue = TimerQueue::<char, 4>::new();
        for (deadline, value) in [(30, 'c'), (10, 'a'), (30, 'd'), (20, 'b')] {
            queue.insert(deadline, value).unwrap();
        }
        assert_eq!(queue.insert(1, 'x'), Err(Full));
        assert_eq!(queue.next_deadline(), Some(10));
        assert_eq!(queue.pop_expired(9), None);
        assert_eq!(queue.pop_expired(29), Some('a'));
        assert_eq!(queue.pop_expired(29), Some('b'));
        assert_eq!(queue.pop_expired(29), None);
        assert_eq!(queue.pop_expired(30), Some('c'));
        assert_eq!(queue.pop_expired(30), Some('d'));
        assert_eq!(queue.next_deadline(), None);
    }

    #[test]
    fn old_identifiers_do_not_cancel_new_timers() {
        let mut queue = TimerQueue::<u8, 1>::new();
        let first = queue.insert(1, 1).unwrap();
        assert_eq!(queue.cancel(first), Some(1));
        assert_eq!(queue.cancel(first), None);
        let second = queue.insert(1, 2).unwrap();
        assert_eq!(queue.cancel(first), None);
        assert_eq!(queue.pop_expired(1), Some(2));
        assert_eq!(queue.cancel(second), None);
    }
}

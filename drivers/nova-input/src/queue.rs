use core::time::Duration;

use crate::{Event, EventKind};

/// Eventi in attesa di essere letti.
///
/// Se non c'è posto va perso l'intero gruppo, mai una parte, e tutto ciò che segue finché il client non ha
/// letto il resto: poi riceve [`EventKind::Lost`].
pub struct Queue<'a> {
    events: &'a mut [Event],
    start: usize,
    count: usize,
    /// Istante della prima perdita.
    lost: Option<Duration>,
}

impl<'a> Queue<'a> {
    /// Usa questo spazio, il cui contenuto non conta, per gli eventi di un client che tarda a leggere.
    pub fn new(events: &'a mut [Event]) -> Self {
        Self {
            events,
            start: 0,
            count: 0,
            lost: None,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.count == 0 && self.lost.is_none()
    }

    /// Aggiunge eventi avvenuti insieme.
    pub fn push(&mut self, time: Duration, kinds: &[EventKind]) {
        if self.lost.is_some() || kinds.is_empty() {
            return;
        }
        if kinds.len() > self.events.len() - self.count {
            self.lose(time);
            return;
        }
        for (index, kind) in kinds.iter().enumerate() {
            let position = (self.start + self.count) % self.events.len();
            self.events[position] = Event {
                time,
                is_last: index + 1 == kinds.len(),
                kind: *kind,
            };
            self.count += 1;
        }
    }

    /// Ricorda che alcuni eventi mancano.
    pub fn lose(&mut self, time: Duration) {
        self.lost.get_or_insert(time);
    }

    /// Dimentica tutto.
    pub fn clear(&mut self) {
        (self.start, self.count, self.lost) = (0, 0, None);
    }
}

impl Iterator for Queue<'_> {
    type Item = Event;

    fn next(&mut self) -> Option<Event> {
        if self.count == 0 {
            return self.lost.take().map(|time| Event {
                time,
                is_last: true,
                kind: EventKind::Lost,
            });
        }
        let event = self.events[self.start];
        self.start = (self.start + 1) % self.events.len();
        self.count -= 1;
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUEUE_LENGTH: usize = 50;
    const EMPTY: Event = Event {
        time: Duration::ZERO,
        is_last: true,
        kind: EventKind::Lost,
    };

    fn key(code: usize) -> EventKind {
        EventKind::Key {
            code: code as u16,
            is_pressed: true,
        }
    }

    #[test]
    fn events_keep_order_groups_and_time() {
        let mut events = [EMPTY; QUEUE_LENGTH];
        let mut queue = Queue::new(&mut events);
        // Più giri della memoria.
        for round in 0..3 * QUEUE_LENGTH {
            let time = Duration::from_millis(round as u64);
            queue.push(time, &[key(round), key(round + 1), key(round + 2)]);
            queue.push(time, &[]);
            for index in 0..3 {
                let expected = Event {
                    time,
                    is_last: index == 2,
                    kind: key(round + index),
                };
                assert_eq!(queue.next(), Some(expected));
            }
            assert!(queue.is_empty() && queue.next().is_none());
        }
    }

    #[test]
    fn a_slow_reader_learns_that_events_are_missing() {
        let mut events = [EMPTY; QUEUE_LENGTH];
        let mut queue = Queue::new(&mut events);
        let time = Duration::from_secs;
        queue.push(time(1), &[key(1); QUEUE_LENGTH - 1]);
        // Un gruppo che non entra per intero va perso tutto, e con lui i successivi.
        queue.push(time(2), &[key(2); 2]);
        queue.push(time(3), &[key(3)]);
        assert_eq!(
            queue.by_ref().take(QUEUE_LENGTH - 1).count(),
            QUEUE_LENGTH - 1
        );
        queue.push(time(4), &[key(4)]);
        let lost = Event {
            time: time(2),
            is_last: true,
            kind: EventKind::Lost,
        };
        assert!(!queue.is_empty());
        assert_eq!(queue.next(), Some(lost));
        assert_eq!(queue.next(), None);
        queue.push(time(5), &[key(5)]);
        assert_eq!(queue.next().map(|event| event.kind), Some(key(5)));

        queue.push(time(6), &[key(6)]);
        queue.lose(time(6));
        queue.clear();
        assert!(queue.is_empty() && queue.next().is_none());
    }
}

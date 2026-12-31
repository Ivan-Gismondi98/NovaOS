//! Quanti dati una connessione può tenere in viaggio.
//!
//! Prima che arrivi una conferma si può inviare solo ciò che l'altra parte ha posto per ricevere. Con un server
//! lontano 100 millisecondi, 32 KiB di posto bastano per 2,6 Mbit/s, anche con una fibra. Dare subito molta memoria a
//! ogni connessione sarebbe uno spreco: cresce solo quella che la usa.

use core::time::Duration;

/// Byte di partenza per direzione, per ogni connessione TCP.
pub(crate) const START: usize = 32 * 1024;
/// Oltre non cresce: bastano per 80 Mbit/s con 100 millisecondi, e per 400 con 20.
pub(crate) const MOST: usize = 1024 * 1024;

/// Una direzione di una connessione.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pace {
    /// Inizio del viaggio in corso, e byte passati da allora.
    since: Option<Duration>,
    count: usize,
}

impl Pace {
    /// Sono passati altri byte. `trip` è il tempo di andata e ritorno. Restituisce quanto posto serve, se quello che c'è,
    /// `capacity`, sta frenando la connessione: in un viaggio ne è passato almeno un
    /// terzo. Di più non può, perché il posto si annuncia prima che il programma legga ciò che è appena arrivato.
    pub(crate) fn pass(
        &mut self,
        count: usize,
        now: Duration,
        trip: Duration,
        capacity: usize,
    ) -> Option<usize> {
        self.count += count;
        let since = *self.since.get_or_insert(now);
        // Sulla rete di casa un viaggio può durare meno di quanto si misura.
        if now.saturating_sub(since) < trip.max(Duration::from_millis(1)) {
            return None;
        }
        let passed = self.count;
        *self = Self {
            since: Some(now),
            count: 0,
        };
        (passed * 3 >= capacity && capacity < MOST).then(|| (capacity * 2).min(MOST))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIP: Duration = Duration::from_millis(100);

    #[test]
    fn only_busy_connections_grow() {
        let mut pace = Pace::default();
        let mut now = Duration::from_secs(5);
        // Poco alla volta: basta lo spazio che c'è.
        for _ in 0..100 {
            now += TRIP;
            assert_eq!(pace.pass(1000, now, TRIP, START), None);
        }
        // Tutto lo spazio a ogni viaggio.
        let mut capacity = START;
        for _ in 0..10 {
            assert_eq!(
                pace.pass(capacity / 2, now + TRIP / 2, TRIP, capacity),
                None
            );
            now += TRIP;
            capacity = pace
                .pass(capacity / 2, now, TRIP, capacity)
                .unwrap_or(capacity);
        }
        assert_eq!(capacity, MOST);
    }

    #[test]
    fn a_pause_is_not_speed() {
        let mut pace = Pace::default();
        assert_eq!(pace.pass(10, Duration::ZERO, TRIP, START), None);
        assert_eq!(pace.pass(10, Duration::from_secs(60), TRIP, START), None);
    }
}

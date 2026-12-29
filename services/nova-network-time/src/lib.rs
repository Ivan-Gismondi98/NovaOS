//! Data e ora dalla rete: quando chiederle. Le regole su che cosa farne sono in `nova-clock-protocol`.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
pub mod service;
#[cfg(target_os = "nova")]
mod source;

use std::time::Duration;

/// Attesa dopo una risposta. Un computer sbaglia di solito meno di un secondo ogni quattro ore.
pub const INTERVAL: Duration = Duration::from_hours(4);
/// Attesa dopo il primo tentativo non riuscito, per esempio perché la rete non è ancora pronta. Raddoppia a ogni altro.
const FIRST_RETRY: Duration = Duration::from_secs(10);
const LAST_RETRY: Duration = Duration::from_hours(1);

/// Quando chiedere l'ora. I tempi sono dall'accensione, che regolare la data non cambia.
#[derive(Debug, Default)]
pub struct Schedule {
    next: Duration,
    failures: u32,
}

impl Schedule {
    /// I server sono cambiati: si chiede subito.
    pub fn restart(&mut self) {
        *self = Self::default();
    }

    /// Quanto manca. Zero se è il momento.
    #[must_use]
    pub fn time_left(&self, now: Duration) -> Duration {
        self.next.saturating_sub(now)
    }

    pub fn finish(&mut self, now: Duration, is_done: bool) {
        let wait = if is_done {
            self.failures = 0;
            INTERVAL
        } else {
            let wait = FIRST_RETRY.saturating_mul(1 << self.failures.min(16));
            self.failures += 1;
            wait.min(LAST_RETRY)
        };
        self.next = now + wait;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_server_is_asked_less_and_less() {
        let mut schedule = Schedule::default();
        let mut now = Duration::from_secs(5);
        assert_eq!(schedule.time_left(now), Duration::ZERO);
        let mut waits = Vec::new();
        for _ in 0..40 {
            schedule.finish(now, false);
            waits.push(schedule.time_left(now).as_secs());
            now += schedule.time_left(now);
            assert_eq!(schedule.time_left(now), Duration::ZERO);
        }
        assert_eq!(waits[..4], [10, 20, 40, 80]);
        assert_eq!(waits[9..], [3600; 31]);
        schedule.finish(now, true);
        assert_eq!(schedule.time_left(now), INTERVAL);
        schedule.finish(now + INTERVAL, false);
        assert_eq!(schedule.time_left(now + INTERVAL), FIRST_RETRY);
        schedule.restart();
        assert_eq!(schedule.time_left(now), Duration::ZERO);
    }
}

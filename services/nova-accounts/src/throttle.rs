//! Attese crescenti dopo le password sbagliate.

use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

/// Tentativi sbagliati senza conseguenze.
const FREE: u32 = 5;
const FIRST_DELAY: Duration = Duration::from_secs(30);
const MAX_DELAY: Duration = Duration::from_secs(15 * 60);
/// Nomi ricordati insieme.
const MAX_NAMES: usize = 64;

#[derive(Debug)]
struct Entry {
    name: String,
    failures: u32,
    blocked_until: Duration,
}

/// Tratta allo stesso modo i nomi esistenti e quelli inventati, così non rivela quali esistono.
#[derive(Debug, Default)]
pub struct Throttle(Vec<Entry>);

impl Throttle {
    /// Tempo da attendere prima di un altro tentativo, zero se si può provare subito.
    #[must_use]
    pub fn delay(&self, name: &str, now: Duration) -> Duration {
        let entry = self.0.iter().find(|entry| entry.name == name);
        entry.map_or(Duration::ZERO, |entry| {
            entry.blocked_until.saturating_sub(now)
        })
    }

    pub fn failed(&mut self, name: &str, now: Duration) {
        // Dopo un'attesa intera senza altri errori si ricomincia da capo.
        self.0.retain(|entry| now < entry.blocked_until + MAX_DELAY);
        if !self.0.iter().any(|entry| entry.name == name) {
            if self.0.len() == MAX_NAMES {
                // Si dimentica chi ha sbagliato meno.
                let least = (0..self.0.len()).min_by_key(|index| self.0[*index].failures);
                self.0.swap_remove(least.unwrap_or(0));
            }
            self.0.push(Entry {
                name: name.into(),
                failures: 0,
                blocked_until: now,
            });
        }
        for entry in self.0.iter_mut().filter(|entry| entry.name == name) {
            entry.failures = entry.failures.saturating_add(1);
            let extra = entry.failures.checked_sub(FREE);
            let delay = extra.map_or(Duration::ZERO, |extra| {
                FIRST_DELAY.saturating_mul(1 << extra.min(16))
            });
            entry.blocked_until = now + delay.min(MAX_DELAY);
        }
    }

    pub fn succeeded(&mut self, name: &str) {
        self.0.retain(|entry| entry.name != name);
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn delays_grow_up_to_a_limit() {
        let mut throttle = Throttle::default();
        let mut now = SECOND;
        for _ in 1..FREE {
            throttle.failed("mario", now);
            assert_eq!(throttle.delay("mario", now), Duration::ZERO);
        }
        for expected in [30, 60, 120, 240, 480, 900, 900] {
            throttle.failed("mario", now);
            assert_eq!(throttle.delay("mario", now), expected * SECOND);
            assert_eq!(throttle.delay("anna", now), Duration::ZERO);
            now += expected * SECOND;
            assert_eq!(throttle.delay("mario", now), Duration::ZERO);
        }
        throttle.succeeded("mario");
        throttle.failed("mario", now);
        assert_eq!(throttle.delay("mario", now), Duration::ZERO);
    }

    #[test]
    fn old_failures_are_forgotten() {
        let mut throttle = Throttle::default();
        for _ in 0..FREE {
            throttle.failed("mario", SECOND);
        }
        throttle.failed("mario", SECOND + FIRST_DELAY + MAX_DELAY);
        let now = SECOND + FIRST_DELAY + MAX_DELAY;
        assert_eq!(throttle.delay("mario", now), Duration::ZERO);
    }

    #[test]
    fn invented_names_do_not_unblock_the_others() {
        let mut throttle = Throttle::default();
        for _ in 0..FREE {
            throttle.failed("mario", SECOND);
        }
        for index in 0..10 * MAX_NAMES {
            throttle.failed(&format!("inventato-{index}"), SECOND);
        }
        assert_eq!(throttle.0.len(), MAX_NAMES);
        assert_eq!(throttle.delay("mario", SECOND), FIRST_DELAY);
    }
}

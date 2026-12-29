//! Tempo ricavato dal contatore veloce del processore, dopo averne misurato la frequenza su un contatore di riferimento.

use crate::NANOS_PER_SECOND;

/// Un istante letto da entrambi i contatori.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instant {
    /// Secondo l'orologio di riferimento.
    pub nanos: u64,
    /// Secondo il contatore veloce.
    pub cycles: u64,
}

/// Legge il tempo dal contatore veloce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    pub start: Instant,
    /// Nanosecondi per ciclo, con 32 bit dopo la virgola.
    pub rate: u64,
}

impl Pace {
    /// Misura la frequenza tra due istanti, e parte dal secondo. `None` se non è quella di un processore.
    #[must_use]
    pub fn measure(first: Instant, second: Instant) -> Option<Self> {
        /// In hertz.
        const POSSIBLE: core::ops::RangeInclusive<u128> = 100_000_000..=20_000_000_000;
        let nanos = u128::from(second.nanos.checked_sub(first.nanos)?);
        let cycles = u128::from(second.cycles.checked_sub(first.cycles)?);
        let frequency = (cycles * u128::from(NANOS_PER_SECOND)).checked_div(nanos)?;
        if !POSSIBLE.contains(&frequency) {
            return None;
        }
        Some(Self {
            start: second,
            rate: u64::try_from((nanos << 32) / cycles).ok()?,
        })
    }

    /// Un processore appena più indietro degli altri ottiene l'istante iniziale.
    #[must_use]
    pub fn nanos(&self, cycles: u64) -> u64 {
        let cycles = cycles.saturating_sub(self.start.cycles);
        let nanos = (u128::from(cycles) * u128::from(self.rate)) >> 32;
        self.start
            .nanos
            .saturating_add(u64::try_from(nanos).unwrap_or(u64::MAX))
    }

    /// Il contatore veloce ha tenuto il passo di quello di riferimento tra due istanti.
    #[must_use]
    pub fn agrees(&self, first: Instant, second: Instant) -> bool {
        /// Le due letture di un istante non sono simultanee.
        const MARGIN: u64 = 50_000;
        let expected = second.nanos.saturating_sub(first.nanos);
        let found = self
            .nanos(second.cycles)
            .saturating_sub(self.nanos(first.cycles));
        second.cycles >= first.cycles && expected.abs_diff(found) <= MARGIN + expected / 1000
    }

    /// In hertz.
    #[must_use]
    pub fn frequency(&self) -> u64 {
        let frequency = (u128::from(NANOS_PER_SECOND) << 32) / u128::from(self.rate.max(1));
        u64::try_from(frequency).unwrap_or(u64::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREQUENCY: u64 = 2_918_400_000;

    /// Un istante dopo `nanos` nanosecondi, con il contatore partito da `offset`.
    fn at(nanos: u64, offset: u64) -> Instant {
        let cycles = u128::from(nanos) * u128::from(FREQUENCY) / u128::from(NANOS_PER_SECOND);
        Instant {
            nanos,
            cycles: offset + cycles as u64,
        }
    }

    #[test]
    fn a_year_drifts_less_than_the_measure() {
        const YEAR: u64 = 365 * 86400 * NANOS_PER_SECOND;
        let pace = Pace::measure(at(5, 77), at(NANOS_PER_SECOND, 77)).unwrap();
        assert!(pace.frequency().abs_diff(FREQUENCY) < 100);
        assert_eq!(
            pace.nanos(at(NANOS_PER_SECOND, 77).cycles),
            NANOS_PER_SECOND
        );
        let after = at(YEAR, 77);
        assert!(pace.nanos(after.cycles).abs_diff(YEAR) < YEAR / 10_000_000);
        // Un processore più indietro, e il contatore più grande possibile.
        assert_eq!(pace.nanos(0), NANOS_PER_SECOND);
        assert!(pace.nanos(u64::MAX) > YEAR);
    }

    #[test]
    fn impossible_measures_are_refused() {
        let start = at(NANOS_PER_SECOND, 0);
        let other = |nanos, cycles| Instant { nanos, cycles };
        for end in [
            start,
            // Fermo, indietro, troppo lento e troppo veloce.
            other(2 * NANOS_PER_SECOND, start.cycles),
            other(2 * NANOS_PER_SECOND, 0),
            other(2 * NANOS_PER_SECOND, start.cycles + 1_000_000),
            other(NANOS_PER_SECOND + 1000, start.cycles + 1_000_000_000),
            other(0, start.cycles + 1),
        ] {
            assert_eq!(Pace::measure(start, end), None);
        }
    }

    #[test]
    fn a_counter_that_changes_pace_is_noticed() {
        let (first, second) = (at(NANOS_PER_SECOND, 0), at(2 * NANOS_PER_SECOND, 0));
        let pace = Pace::measure(at(0, 0), first).unwrap();
        assert!(pace.agrees(first, second));
        let changed = |cycles| Instant { cycles, ..second };
        assert!(pace.agrees(first, changed(second.cycles + 100_000)));
        assert!(!pace.agrees(first, changed(second.cycles + FREQUENCY / 100)));
        assert!(!pace.agrees(first, changed(second.cycles - FREQUENCY / 100)));
        assert!(!pace.agrees(first, changed(3)));
    }
}

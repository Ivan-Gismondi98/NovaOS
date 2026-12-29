//! Calcoli dell'orologio e coda dei timer.
//!
//! Il crate non legge l'hardware: riceve valori già letti, quindi si prova su Linux.

#![no_std]
#![forbid(unsafe_code)]

mod queue;
mod steady;

pub use queue::{Full, TimerId, TimerQueue};
pub use steady::{Instant, Pace};

pub const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// Orologio che non torna mai indietro, ricavato da un contatore che riparte da zero.
///
/// Il contatore va letto almeno una volta per giro, altrimenti si perde un giro intero.
#[derive(Clone, Debug)]
pub struct Clock {
    mask: u64,
    frequency: u64,
    last: u64,
    /// Nanosecondi trascorsi e resto della divisione, per non accumulare arrotondamenti.
    nanos: u64,
    remainder: u64,
}

impl Clock {
    /// # Panics
    ///
    /// Se `bits` o `frequency`, in hertz, non sono utilizzabili.
    #[must_use]
    pub fn new(bits: u32, frequency: u64, start: u64) -> Self {
        assert!((1..=32).contains(&bits), "contatore non previsto");
        assert!(
            (1..=u64::from(u32::MAX)).contains(&frequency),
            "frequenza non prevista"
        );
        let mask = (1 << bits) - 1;
        Self {
            mask,
            frequency,
            last: start & mask,
            nanos: 0,
            remainder: 0,
        }
    }

    /// Registra il valore attuale del contatore e restituisce i nanosecondi dall'inizio.
    pub fn update(&mut self, value: u64) -> u64 {
        let elapsed = value.wrapping_sub(self.last) & self.mask;
        self.last = value & self.mask;
        // Al massimo 2^32 * 10^9 più un resto minore di 2^32: non supera 64 bit.
        let scaled = elapsed * NANOS_PER_SECOND + self.remainder;
        self.nanos += scaled / self.frequency;
        self.remainder = scaled % self.frequency;
        self.nanos
    }

    /// Riparte da `value` senza contare il tempo trascorso: il contatore si è fermato o azzerato con la sospensione.
    pub fn resume(&mut self, value: u64) {
        self.last = value & self.mask;
    }

    /// Porta avanti l'orologio fino a `nanos`, se è più indietro.
    pub fn advance_to(&mut self, nanos: u64) {
        self.nanos = self.nanos.max(nanos);
    }

    /// Nanosecondi dopo i quali il contatore ricomincia.
    #[must_use]
    pub fn period(&self) -> u64 {
        self.mask * NANOS_PER_SECOND / self.frequency
    }
}

/// Secondi dal 1970 di una data del calendario gregoriano, dal 1970 in poi. `None` se la data non esiste.
#[must_use]
pub fn calendar_seconds(
    [year, month, day]: [u16; 3],
    [hour, minute, second]: [u8; 3],
) -> Option<u64> {
    const DAYS: [u64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let is_leap = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
    let (year, month, day) = (u64::from(year), usize::from(month), u64::from(day));
    let length = |index: usize| DAYS[index] + u64::from(index == 1 && is_leap(year));
    if year < 1970
        || !(1..=12).contains(&month)
        || !(1..=length(month - 1)).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let years: u64 = (1970..year)
        .map(|year| 365 + u64::from(is_leap(year)))
        .sum();
    let days = years + (0..month - 1).map(length).sum::<u64>() + day - 1;
    Some(((days * 24 + u64::from(hour)) * 60 + u64::from(minute)) * 60 + u64::from(second))
}

/// Converte nanosecondi in scatti di un timer, per eccesso: un timer non deve scattare prima.
#[must_use]
pub fn ticks(nanos: u64, frequency: u64) -> u64 {
    let ticks = (u128::from(nanos) * u128::from(frequency)).div_ceil(u128::from(NANOS_PER_SECOND));
    u64::try_from(ticks).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_survives_wraparound_without_drift() {
        const FREQUENCY: u64 = 3_579_545;
        let mut clock = Clock::new(24, FREQUENCY, 0xff_fff0);
        let mut raw: u64 = 0xff_fff0;
        let mut before = 0;
        // Un'ora di letture irregolari.
        let mut total = 0;
        for step in (1..).map(|step: u64| step * 7919 % 0xff_ffff) {
            total += step;
            raw += step;
            let now = clock.update(raw & 0xff_ffff);
            assert!(now >= before);
            before = now;
            if total > 3600 * FREQUENCY {
                break;
            }
        }
        let expected = u128::from(total) * u128::from(NANOS_PER_SECOND) / u128::from(FREQUENCY);
        assert_eq!(u128::from(before), expected);
    }

    #[test]
    fn widest_counter_does_not_overflow() {
        let mut clock = Clock::new(32, 1, 0);
        assert_eq!(
            clock.update(u64::from(u32::MAX)),
            u64::from(u32::MAX) * NANOS_PER_SECOND
        );
        assert_eq!(clock.period(), u64::from(u32::MAX) * NANOS_PER_SECOND);
    }

    #[test]
    fn suspension_is_not_counted() {
        let mut clock = Clock::new(24, 1000, 5000);
        assert_eq!(clock.update(7000), 2 * NANOS_PER_SECOND);
        clock.resume(10);
        assert_eq!(clock.update(1010), 3 * NANOS_PER_SECOND);
        clock.advance_to(10 * NANOS_PER_SECOND);
        clock.advance_to(5);
        assert_eq!(clock.update(2010), 11 * NANOS_PER_SECOND);
    }

    #[test]
    fn calendar_dates_become_seconds() {
        assert_eq!(calendar_seconds([1970, 1, 1], [0, 0, 0]), Some(0));
        assert_eq!(
            calendar_seconds([2000, 2, 29], [23, 59, 59]),
            Some(951_868_799)
        );
        assert_eq!(
            calendar_seconds([2030, 1, 2], [3, 4, 0]),
            Some(1_893_553_440)
        );
        for wrong in [
            [2026, 2, 29],
            [2100, 2, 29],
            [2026, 13, 1],
            [2026, 0, 1],
            [2026, 4, 31],
            [1969, 1, 1],
        ] {
            assert_eq!(calendar_seconds(wrong, [0, 0, 0]), None);
        }
        assert_eq!(calendar_seconds([2026, 1, 1], [24, 0, 0]), None);
    }

    #[test]
    fn ticks_round_up() {
        assert_eq!(ticks(0, 1000), 0);
        assert_eq!(ticks(1, 1000), 1);
        assert_eq!(ticks(NANOS_PER_SECOND, 1000), 1000);
        assert_eq!(ticks(u64::MAX, u64::MAX), u64::MAX);
    }
}

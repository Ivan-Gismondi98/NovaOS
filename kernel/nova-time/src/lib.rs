//! Calcoli dell'orologio e coda dei timer.
//!
//! Il crate non legge l'hardware: riceve valori già letti, quindi si prova su Linux.

#![no_std]
#![forbid(unsafe_code)]

mod queue;

pub use queue::{Full, TimerId, TimerQueue};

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

    /// Nanosecondi dopo i quali il contatore ricomincia.
    #[must_use]
    pub fn period(&self) -> u64 {
        self.mask * NANOS_PER_SECOND / self.frequency
    }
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
    fn ticks_round_up() {
        assert_eq!(ticks(0, 1000), 0);
        assert_eq!(ticks(1, 1000), 1);
        assert_eq!(ticks(NANOS_PER_SECOND, 1000), 1000);
        assert_eq!(ticks(u64::MAX, u64::MAX), u64::MAX);
    }
}

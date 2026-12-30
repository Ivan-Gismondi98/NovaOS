//! Unione dei suoni. Usa solo numeri interi, perché i programmi non hanno registri per quelli con la
//! virgola.

use nova_audio_protocol::{Tone, Volume};
use nova_sound::{CHANNELS, PERIOD, Period};

use crate::effects::{Equalizer, Limiter, Wide};

/// Moltiplicatore di un suono, tra 0 e 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gain(pub(crate) u32);

/// Valore che corrisponde a 1.
pub(crate) const ONE: u32 = 1 << 16;

impl Gain {
    pub const FULL: Self = Self(ONE);

    /// Applica entrambi i moltiplicatori.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self((u64::from(self.0) * u64::from(other.0) / u64::from(ONE)) as u32)
    }
}

impl From<Volume> for Gain {
    /// Il cubo del volume: l'orecchio percepisce così variazioni quasi uniformi.
    fn from(volume: Volume) -> Self {
        if volume.is_muted {
            return Self(0);
        }
        let level = u64::from(volume.level());
        let max = u64::from(Volume::MAX);
        Self((level.pow(3) * u64::from(ONE) / max.pow(3)) as u32)
    }
}

/// Moltiplicatore che cambia un po' alla volta, nel corso di un periodo: un salto si sentirebbe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fade {
    from: Gain,
    to: Gain,
}

impl Fade {
    #[must_use]
    pub fn new(from: Gain, to: Gain) -> Self {
        Self { from, to }
    }

    /// Moltiplicatore di un campione del periodo. L'ultimo ha già quello finale.
    fn at(self, frame: usize) -> i64 {
        let (from, to) = (i64::from(self.from.0), i64::from(self.to.0));
        from + (to - from) * (frame as i64 + 1) / PERIOD as i64
    }
}

/// Somma di più suoni per un periodo.
pub struct Mix {
    sums: Wide,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            sums: [[0; CHANNELS]; PERIOD],
        }
    }
}

impl Mix {
    /// Aggiunge un suono. Se ne possono aggiungere più di 60000 senza superare i limiti dei numeri.
    pub fn add(&mut self, period: &Period, fade: Fade) {
        for (index, (sums, frame)) in self.sums.iter_mut().zip(period).enumerate() {
            let gain = fade.at(index);
            for (sum, sample) in sums.iter_mut().zip(frame) {
                *sum += (i64::from(*sample) * gain / i64::from(ONE)) as i32;
            }
        }
    }

    /// Risultato, con il volume, i toni e il limite di tutto il computer.
    #[must_use]
    pub fn finish(mut self, fade: Fade, tone: Tone, master: &mut Master) -> Period {
        for (index, sums) in self.sums.iter_mut().enumerate() {
            let gain = fade.at(index);
            for sum in sums {
                *sum = (i64::from(*sum) * gain / i64::from(ONE)) as i32;
            }
        }
        master.equalizer.apply(&mut self.sums, tone);
        master.limiter.apply(&self.sums)
    }
}

/// Effetti su tutto il suono, che continuano da un periodo al successivo.
#[derive(Default)]
pub struct Master {
    equalizer: Equalizer,
    limiter: Limiter,
}

#[cfg(test)]
mod tests {
    use nova_sound::SILENCE;

    use super::*;

    const STEADY: Fade = Fade {
        from: Gain::FULL,
        to: Gain::FULL,
    };

    fn finish(mix: Mix, fade: Fade) -> Period {
        mix.finish(fade, Tone::FLAT, &mut Master::default())
    }

    fn gain(level: u8) -> Gain {
        Volume::new(level, false).unwrap().into()
    }

    fn period(seed: i32) -> Period {
        core::array::from_fn(|index| {
            let value = (index as i32 * 271 + seed * 7919) as i16;
            [value, !value]
        })
    }

    #[test]
    fn one_sound_at_full_volume_passes_unchanged() {
        assert_eq!(gain(Volume::MAX), Gain::FULL);
        let mut mix = Mix::default();
        mix.add(&period(3), STEADY);
        assert_eq!(finish(mix, STEADY), period(3));
        assert_eq!(finish(Mix::default(), STEADY), SILENCE);
    }

    #[test]
    fn sounds_add_up_within_the_limits_of_a_sample() {
        let quiet = |seed| period(seed).map(|frame| frame.map(|sample| sample / 5));
        let mut mix = Mix::default();
        for seed in 0..5 {
            mix.add(&quiet(seed), STEADY);
        }
        let result = finish(mix, STEADY);
        for (index, frame) in result.iter().enumerate() {
            for (channel, sample) in frame.iter().enumerate() {
                let sum: i32 = (0..5)
                    .map(|seed| i32::from(quiet(seed)[index][channel]))
                    .sum();
                assert_eq!(i32::from(*sample), sum);
            }
        }
        // Il volume generale vale prima del limite.
        let loud = [[30_000, -30_000]; PERIOD];
        let quarter = Gain(ONE / 4);
        for (gain, last) in [(quarter, 30_000), (Gain::FULL, 32_767)] {
            let mut mix = Mix::default();
            for _ in 0..4 {
                mix.add(&loud, STEADY);
            }
            let result = finish(mix, Fade::new(gain, gain));
            assert!(result[PERIOD - 1][0].abs_diff(last) <= 1);
        }
    }

    #[test]
    fn volume_follows_the_ear_and_reaches_silence() {
        assert_eq!(gain(50), Gain(ONE / 8));
        assert_eq!(gain(0), Gain(0));
        assert_eq!(Gain::from(Volume::new(80, true).unwrap()), Gain(0));
        for level in 1..=Volume::MAX {
            assert!(gain(level).0 >= gain(level - 1).0);
        }
        assert_eq!(gain(50).and(gain(50)), Gain(ONE / 64));
        assert_eq!(gain(70).and(Gain::FULL), gain(70));
    }

    #[test]
    fn changes_are_gradual_and_complete_within_a_period() {
        let flat = [[10_000, -10_000]; PERIOD];
        for (from, to) in [(Gain::FULL, Gain(0)), (Gain(0), Gain::FULL)] {
            let mut mix = Mix::default();
            mix.add(&flat, Fade::new(from, to));
            let result = finish(mix, STEADY);
            let last = if to == Gain::FULL { 10_000 } else { 0 };
            assert_eq!(result[PERIOD - 1], [last, -last]);
            let mut previous = if to == Gain::FULL { 0 } else { 10_000 };
            for [left, right] in result {
                assert_eq!(left, -right);
                assert!(i16::abs_diff(left, previous) <= 10_000 / PERIOD as u16 + 2);
                previous = left;
            }
        }
    }
}

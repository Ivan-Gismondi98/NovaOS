//! Dal formato delle voci a quello del servizio audio.

use std::f32::consts::PI;

/// Campioni al secondo di eSpeak NG.
pub const SOURCE_RATE: usize = 22_050;
/// Campioni al secondo del servizio audio.
pub const RATE: usize = 48_000;

/// Campioni di partenza che contribuiscono a ciascuno di quelli d'arrivo.
const TAPS: usize = 16;

pub struct Converter {
    /// Pesi dei campioni di partenza per ogni posizione tra due di loro. Con la sola interpolazione tra i due vicini si
    /// sente un fruscio acuto.
    weights: Vec<[f32; TAPS]>,
    /// Posizioni da un campione d'arrivo al successivo.
    step: usize,
}

impl Converter {
    /// Per una voce con `rate` campioni al secondo.
    pub fn new(rate: usize) -> Self {
        let common = common_divisor(RATE, rate);
        let positions = RATE / common;
        let rows = (0..positions).map(|position| {
            let fraction = position as f32 / positions as f32;
            let row: [f32; TAPS] = std::array::from_fn(|tap| {
                let distance = tap as f32 - (TAPS / 2 - 1) as f32 - fraction;
                let window = 0.5 + 0.5 * (PI * distance / (TAPS / 2) as f32).cos();
                sinc(distance) * window
            });
            // Un suono costante deve restare tale.
            let total: f32 = row.iter().sum();
            row.map(|weight| weight / total)
        });
        Self {
            weights: rows.collect(),
            step: rate / common,
        }
    }

    /// Quanti campioni diventano `length` campioni di partenza.
    pub fn length(&self, length: usize) -> usize {
        length * self.weights.len() / self.step
    }

    /// Come [`Self::length`], se altri campioni di partenza devono ancora arrivare: quelli d'arrivo che ne dipendono non
    /// si contano.
    pub fn ready(&self, length: usize) -> usize {
        self.length(length.saturating_sub(TAPS / 2))
    }

    /// Campione d'arrivo numero `index`. Oltre i due estremi c'è silenzio.
    pub fn sample(&self, source: &[i16], index: usize) -> i16 {
        let position = index * self.step;
        let weights = &self.weights[position % self.weights.len()];
        // `first` è avanti di TAPS / 2 - 1, così non diventa mai negativo.
        let first = position / self.weights.len();
        let mut total = 0.0;
        for (tap, weight) in weights.iter().enumerate() {
            let sample = (first + tap)
                .checked_sub(TAPS / 2 - 1)
                .and_then(|index| source.get(index));
            total += weight * f32::from(sample.copied().unwrap_or_default());
        }
        // La conversione si ferma ai valori estremi.
        total.round() as i16
    }
}

fn common_divisor(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn sinc(x: f32) -> f32 {
    if x == 0.0 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frequenze delle due voci.
    const RATES: [usize; 2] = [SOURCE_RATE, 24_000];

    fn convert(rate: usize, source: &[i16]) -> Vec<i16> {
        let converter = Converter::new(rate);
        (0..converter.length(source.len()))
            .map(|index| converter.sample(source, index))
            .collect()
    }

    #[test]
    fn duration_is_preserved() {
        for rate in RATES {
            assert_eq!(Converter::new(rate).length(rate), RATE);
            assert_eq!(convert(rate, &[]), []);
        }
    }

    #[test]
    fn constant_sound_stays_constant() {
        for rate in RATES {
            let result = convert(rate, &[1000; 220]);
            let mut middle = result[20..400].iter();
            assert!(middle.all(|sample| (999..=1001).contains(sample)));
        }
    }

    #[test]
    fn tone_is_preserved() {
        let tone = |rate: usize, index: usize| {
            (2.0 * PI * 1000.0 * index as f32 / rate as f32).sin() * 20_000.0
        };
        for rate in RATES {
            let source: Vec<_> = (0..rate / 10)
                .map(|index| tone(rate, index) as i16)
                .collect();
            let result = convert(rate, &source);
            for (index, sample) in result.iter().enumerate().skip(50).take(4500) {
                assert!((f32::from(*sample) - tone(RATE, index)).abs() < 100.0);
            }
        }
    }

    #[test]
    fn loudest_sound_does_not_wrap() {
        let source: Vec<_> = (0..400)
            .map(|index| if index % 40 < 20 { i16::MAX } else { i16::MIN })
            .collect();
        for rate in RATES {
            let result = convert(rate, &source);
            let length = |length| Converter::new(rate).length(length);
            // A metà di ogni semionda il segno è quello giusto.
            assert!(result[length(210)] > 30_000);
            assert!(result[length(230)] < -30_000);
        }
    }

    #[test]
    fn ready_samples_do_not_change() {
        let source: Vec<_> = (0..300).map(|index| (index * 97 % 5000) as i16).collect();
        for rate in RATES {
            let converter = Converter::new(rate);
            assert_eq!(converter.ready(0), 0);
            for length in [9, 10, 150] {
                for index in 0..converter.ready(length) {
                    let expected = converter.sample(&source, index);
                    assert_eq!(converter.sample(&source[..length], index), expected);
                }
            }
        }
    }
}

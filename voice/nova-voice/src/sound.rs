//! Dal formato di eSpeak NG a quello del servizio audio.

use std::f32::consts::PI;

/// Campioni al secondo di eSpeak NG.
pub const SOURCE_RATE: usize = 22_050;
/// Campioni al secondo del servizio audio.
pub const RATE: usize = 48_000;
/// Tra due campioni di partenza ci sono tante posizioni quante ne indica il rapporto ridotto, 320 a 147.
const POSITIONS: usize = 320;
const STEP: usize = 147;
const _: () = assert!(RATE * STEP == SOURCE_RATE * POSITIONS);

/// Campioni di partenza che contribuiscono a ciascuno di quelli d'arrivo.
const TAPS: usize = 16;

/// Pesi dei campioni di partenza per ogni posizione. Con la sola interpolazione tra i due campioni vicini si sente un
/// fruscio acuto.
pub struct Converter(Vec<[f32; TAPS]>);

impl Default for Converter {
    fn default() -> Self {
        let rows = (0..POSITIONS).map(|position| {
            let fraction = position as f32 / POSITIONS as f32;
            let row: [f32; TAPS] = std::array::from_fn(|tap| {
                let distance = tap as f32 - (TAPS / 2 - 1) as f32 - fraction;
                let window = 0.5 + 0.5 * (PI * distance / (TAPS / 2) as f32).cos();
                sinc(distance) * window
            });
            // Un suono costante deve restare tale.
            let total: f32 = row.iter().sum();
            row.map(|weight| weight / total)
        });
        Self(rows.collect())
    }
}

impl Converter {
    /// Quanti campioni diventano `length` campioni di partenza.
    pub fn length(length: usize) -> usize {
        length * POSITIONS / STEP
    }

    /// Campione d'arrivo numero `index`. Oltre i due estremi c'è silenzio.
    pub fn sample(&self, source: &[i16], index: usize) -> i16 {
        let position = index * STEP;
        let weights = &self.0[position % POSITIONS];
        // `first` è avanti di TAPS / 2 - 1, così non diventa mai negativo.
        let first = position / POSITIONS;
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

    fn convert(source: &[i16]) -> Vec<i16> {
        let converter = Converter::default();
        (0..Converter::length(source.len()))
            .map(|index| converter.sample(source, index))
            .collect()
    }

    #[test]
    fn duration_is_preserved() {
        assert_eq!(Converter::length(SOURCE_RATE), RATE);
        assert_eq!(convert(&[]), []);
    }

    #[test]
    fn constant_sound_stays_constant() {
        let result = convert(&[1000; 200]);
        assert!(
            result[20..400]
                .iter()
                .all(|sample| (999..=1001).contains(sample))
        );
    }

    #[test]
    fn tone_is_preserved() {
        let tone = |rate: usize, index: usize| {
            (2.0 * PI * 1000.0 * index as f32 / rate as f32).sin() * 20_000.0
        };
        let source: Vec<_> = (0..SOURCE_RATE / 10)
            .map(|index| tone(SOURCE_RATE, index) as i16)
            .collect();
        let result = convert(&source);
        for (index, sample) in result.iter().enumerate().skip(50).take(4500) {
            assert!((f32::from(*sample) - tone(RATE, index)).abs() < 100.0);
        }
    }

    #[test]
    fn loudest_sound_does_not_wrap() {
        let source: Vec<_> = (0..400)
            .map(|index| if index % 40 < 20 { i16::MAX } else { i16::MIN })
            .collect();
        let result = convert(&source);
        // A metà di ogni semionda il segno è quello giusto.
        assert!(result[Converter::length(210)] > 30_000);
        assert!(result[Converter::length(230)] < -30_000);
    }
}

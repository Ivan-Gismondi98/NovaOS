//! Da un numero di campioni al secondo a quello del sistema.

use std::f32::consts::PI;

use super::{Frame, RATE, RATES};
use crate::Error;

/// Campioni di partenza, per parte, che contribuiscono a ciascuno di quelli d'arrivo. Di più quando si riducono.
const REACH: f32 = 16.0;

/// Con la sola interpolazione tra due campioni vicini si sentirebbero fruscii: qui ogni campione d'arrivo è la somma pesata
/// di quelli che gli stanno intorno.
pub(super) struct Converter {
    /// Pesi, `taps` per ognuna delle `positions` posizioni possibili tra due campioni di partenza.
    weights: Vec<f32>,
    taps: usize,
    positions: usize,
    /// Quante posizioni separano due campioni d'arrivo.
    step: usize,
    /// Quella del prossimo, a partire dal primo di `known`.
    position: usize,
    known: Vec<Frame>,
}

impl Converter {
    /// `None` se non serve convertire.
    pub(super) fn new(rate: u32) -> Result<Option<Self>, Error> {
        if !RATES.contains(&rate) {
            return Err(Error::Invalid);
        }
        if rate == RATE {
            return Ok(None);
        }
        let divisor = greatest_divisor(rate, RATE);
        let positions = (RATE / divisor) as usize;
        // Le note troppo acute per i campioni d'arrivo si tolgono, altrimenti ne diventerebbero altre.
        let scale = (RATE as f32 / rate as f32).min(1.0);
        let reach = (REACH / scale).ceil() as usize;
        let taps = 2 * reach;
        let mut weights = Vec::with_capacity(positions * taps);
        for position in 0..positions {
            let fraction = position as f32 / positions as f32;
            let row = (0..taps).map(|tap| {
                let distance = tap as f32 - (reach - 1) as f32 - fraction;
                let window = 0.5 + 0.5 * (PI * distance / reach as f32).cos();
                sinc(distance * scale) * window
            });
            let start = weights.len();
            weights.extend(row);
            // Un suono costante deve restare tale.
            let total: f32 = weights[start..].iter().sum();
            for weight in &mut weights[start..] {
                *weight /= total;
            }
        }
        Ok(Some(Self {
            weights,
            taps,
            positions,
            step: (rate / divisor) as usize,
            position: 0,
            // Il primo campione d'arrivo è il primo di partenza, preceduto dal silenzio.
            known: vec![[0; 2]; reach - 1],
        }))
    }

    /// Aggiunge a `target` i campioni che si possono già calcolare: gli ultimi attendono quelli che li seguono.
    pub(super) fn convert(&mut self, source: &[Frame], target: &mut Vec<Frame>) {
        self.known.extend(source);
        while let Some(known) = self
            .known
            .get(self.position / self.positions..)
            .and_then(|known| known.get(..self.taps))
        {
            let row = self.position % self.positions * self.taps;
            let mut total = [0.0; 2];
            for (frame, weight) in known.iter().zip(&self.weights[row..]) {
                for (total, sample) in total.iter_mut().zip(frame) {
                    *total += weight * f32::from(*sample);
                }
            }
            // La conversione si ferma ai valori estremi.
            target.push(total.map(|total| total.round() as i16));
            self.position += self.step;
        }
        let used = (self.position / self.positions).min(self.known.len());
        self.known.drain(..used);
        self.position -= used * self.positions;
    }

    /// Aggiunge i campioni che attendevano. Dopo, la conversione è finita.
    pub(super) fn finish(&mut self, target: &mut Vec<Frame>) {
        self.convert(&vec![[0; 2]; self.taps / 2], target);
    }
}

fn greatest_divisor(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        greatest_divisor(b, a % b)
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

    fn tone(frequency: f64, rate: u32, index: usize) -> f64 {
        let angle = index as f64 * frequency / f64::from(rate) * std::f64::consts::TAU;
        angle.sin() * 20_000.0
    }

    /// Un secondo di una nota, a destra con il segno opposto.
    fn second(frequency: f64, rate: u32) -> Vec<Frame> {
        let sample = |index| tone(frequency, rate, index) as i16;
        (0..rate as usize)
            .map(|index| [sample(index), -sample(index)])
            .collect()
    }

    fn convert(source: &[Frame], rate: u32, part: usize) -> Vec<Frame> {
        let mut converter = Converter::new(rate).unwrap().unwrap();
        let mut target = Vec::new();
        for part in source.chunks(part) {
            converter.convert(part, &mut target);
        }
        converter.finish(&mut target);
        target
    }

    fn others() -> impl Iterator<Item = u32> {
        RATES.into_iter().filter(|rate| *rate != RATE)
    }

    #[test]
    fn duration_and_pitch_are_kept() {
        for rate in others() {
            let result = convert(&second(1000.0, rate), rate, 777);
            assert_eq!(result.len(), RATE as usize, "{rate}");
            // Agli estremi il suono è preceduto e seguito dal silenzio.
            for (index, [left, right]) in result.iter().enumerate().skip(200).take(47_600) {
                let error = f64::from(*left) - tone(1000.0, RATE, index);
                assert!(error.abs() < 60.0, "{rate} {index}: {error}");
                assert!((left + right).abs() <= 1);
            }
        }
    }

    #[test]
    fn parts_do_not_matter() {
        for rate in others() {
            let source = second(440.0, rate);
            assert!(convert(&source, rate, 1) == convert(&source, rate, usize::MAX));
        }
    }

    #[test]
    fn too_high_notes_disappear() {
        for rate in [88_200, 96_000, 176_400, 192_000] {
            let result = convert(&second(30_000.0, rate), rate, usize::MAX);
            let loudest = result[200..47_800].iter().map(|[left, _]| left.abs());
            assert!(loudest.max() < Some(100), "{rate}");
        }
    }

    #[test]
    fn the_loudest_sound_does_not_wrap() {
        let source: Vec<_> = (0..400)
            .map(|index| [if index % 40 < 20 { i16::MAX } else { i16::MIN }; 2])
            .collect();
        let result = convert(&source, 24_000, usize::MAX);
        assert!(result[2 * 210][0] > 30_000 && result[2 * 230][0] < -30_000);
    }
}

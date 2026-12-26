//! Effetti sul suono: limitatore, toni e posizione. Come [`crate::Mix`], usano solo numeri interi.

use nova_audio_protocol::{Position, Tone};
use nova_sound::{CHANNELS, Frame, PERIOD, Period};

use crate::mix::ONE;

/// Suono in corso di elaborazione: può superare i limiti di un campione.
pub(crate) type Wide = [[i32; CHANNELS]; PERIOD];

/// Moltiplica per un valore in 65536-esimi.
fn scale(value: i32, factor: i32) -> i32 {
    (i64::from(value) * i64::from(factor) / i64::from(ONE)) as i32
}

/// Valore intermedio nel corso di un periodo. L'ultimo campione ha già quello finale.
fn between(from: i32, to: i32, index: usize) -> i32 {
    from + ((i64::from(to) - i64::from(from)) * (index as i64 + 1) / PERIOD as i64) as i32
}

/// Abbassa il volume quando più suoni insieme superano il massimo, invece di tagliarne i picchi.
pub(crate) struct Limiter {
    /// In 65536-esimi.
    gain: i32,
}

impl Default for Limiter {
    fn default() -> Self {
        Self { gain: ONE as i32 }
    }
}

impl Limiter {
    /// Campioni in cui il volume scende: 0,7 millisecondi. Un salto si sentirebbe.
    const ATTACK: usize = 32;
    /// Parte della differenza recuperata a ogni periodo: il volume risale in circa un quarto di secondo.
    const RELEASE: i32 = 16;

    /// Un suono entro i limiti esce identico, se non ne segue uno che li superava.
    pub(crate) fn apply(&mut self, sound: &Wide) -> Period {
        let peak = sound.iter().flatten().map(|value| value.unsigned_abs());
        let peak = i64::from(peak.max().unwrap_or(0));
        let one = ONE as i32;
        let max = i64::from(i16::MAX);
        let allowed = if peak > max {
            (max * i64::from(ONE) / peak) as i32
        } else {
            one
        };
        let risen = self.gain + (one - self.gain + Self::RELEASE - 1) / Self::RELEASE;
        let (from, to) = (self.gain, allowed.min(risen));
        self.gain = to;
        core::array::from_fn(|index| {
            let step = (index + 1).min(Self::ATTACK) as i64;
            let gain = if to < from {
                from + (i64::from(to - from) * step / Self::ATTACK as i64) as i32
            } else {
                between(from, to, index)
            };
            // Nei primi campioni il volume può non essere ancora sceso abbastanza.
            sound[index]
                .map(|value| scale(value, gain).clamp(i16::MIN.into(), i16::MAX.into()) as i16)
        })
    }
}

/// Regola bassi e acuti con due filtri del primo ordine.
#[derive(Default)]
pub(crate) struct Equalizer {
    /// Moltiplicatori aggiuntivi di bassi e acuti alla fine dell'ultimo periodo.
    boost: [i32; 2],
    /// Parte bassa del suono, sotto ciascuna delle due frequenze, in 256-esimi.
    low: [[i32; CHANNELS]; 2],
}

impl Equalizer {
    /// Coefficienti dei filtri a 200 e a 4000 Hz, cioè 1 - e^(-2π f / 48000), in 65536-esimi.
    const SPEED: [i32; 2] = [1693, 26_713];

    pub(crate) fn apply(&mut self, sound: &mut Wide, tone: Tone) {
        let from = self.boost;
        let to = [tone.bass(), tone.treble()].map(|level| amplification(level) - ONE as i32);
        self.boost = to;
        if from == [0; 2] && to == [0; 2] {
            // Senza regolazioni il suono non cambia. Un filtro fermo ricomincia da zero.
            self.low = Default::default();
            return;
        }
        for (index, frame) in sound.iter_mut().enumerate() {
            let [bass, treble] = [0, 1].map(|band| between(from[band], to[band], index));
            for (channel, value) in frame.iter_mut().enumerate() {
                let [below, above] = [0, 1].map(|band| {
                    let low = &mut self.low[band][channel];
                    let distance = i64::from(*value) * 256 - i64::from(*low);
                    *low += (distance * i64::from(Self::SPEED[band]) / i64::from(ONE)) as i32;
                    *low / 256
                });
                *value += scale(below, bass) + scale(*value - above, treble);
            }
        }
    }
}

/// Moltiplicatore per un livello in decibel, in 65536-esimi: 10^(dB / 20).
fn amplification(level: i8) -> i32 {
    const LEVELS: [i32; 2 * Tone::MAX as usize + 1] = [
        16_462, 18_471, 20_724, 23_253, 26_090, 29_274, 32_846, 36_854, 41_350, 46_396, 52_057,
        58_409, 65_536, 73_533, 82_505, 92_572, 103_868, 116_541, 130_762, 146_717, 164_619,
        184_706, 207_243, 232_531, 260_904,
    ];
    LEVELS[(level + Tone::MAX) as usize]
}

/// Colloca un suono a sinistra o a destra di chi ascolta: all'orecchio più lontano arriva più debole e
/// poco dopo.
#[derive(Default)]
pub struct Placement {
    /// Alla fine dell'ultimo periodo.
    position: Position,
    /// Ultimi campioni del periodo precedente.
    past: [Frame; Self::HISTORY],
}

impl Placement {
    /// Ritardo massimo tra le orecchie, 0,65 millisecondi, in campioni.
    const DELAY: i32 = 31;
    const HISTORY: usize = Self::DELAY as usize + 1;
    /// Parte tolta all'orecchio più lontano, al massimo: 12 decibel.
    const SHADOW: i32 = ONE as i32 * 3 / 4;

    /// Al centro il suono esce identico.
    #[must_use]
    pub fn apply(&mut self, sound: &Period, position: Position) -> Period {
        let from = self.position;
        self.position = position;
        let past = self.past;
        self.past.copy_from_slice(&sound[PERIOD - Self::HISTORY..]);
        if from == Position::CENTER && position == Position::CENTER {
            return *sound;
        }
        let part = |position: Position| {
            i32::from(position.value()) * ONE as i32 / i32::from(Position::MAX)
        };
        let (from, to) = (part(from), part(position));
        // I due canali, avvicinati tra loro quanto più il suono è di lato: altrimenti da quella parte si
        // perderebbe il contenuto dell'altra.
        let sample = |index: i32, channel: usize, side: i32| {
            let index = index + Self::HISTORY as i32;
            let frame = match past.get(index as usize) {
                Some(frame) => frame,
                None => &sound[index as usize - Self::HISTORY],
            };
            let [own, other] = [frame[channel], frame[1 - channel]].map(i32::from);
            own + scale(other - own, side.abs() / 2)
        };
        core::array::from_fn(|index| {
            let side = between(from, to, index);
            core::array::from_fn(|channel| {
                // Positivo se il suono è dalla parte opposta a questo orecchio.
                let away = if channel == 0 { side } else { -side }.max(0);
                // Tra due campioni si prende un valore intermedio: il ritardo cambia senza scatti.
                let delay = away * Self::DELAY;
                let whole = delay / ONE as i32;
                let index = index as i32 - whole;
                let near = sample(index, channel, side);
                let value = if delay % ONE as i32 == 0 {
                    near
                } else {
                    near + scale(sample(index - 1, channel, side) - near, delay % ONE as i32)
                };
                scale(value, ONE as i32 - scale(Self::SHADOW, away)) as i16
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::TAU;

    use super::*;

    fn tone(bass: i8, treble: i8) -> Tone {
        Tone::new(bass, treble).unwrap()
    }

    fn position(value: i8) -> Position {
        Position::new(value).unwrap()
    }

    fn noise() -> Period {
        core::array::from_fn(|index| [(index * 7919) as i16, (index * 271) as i16])
    }

    #[test]
    fn limiter_lowers_loud_sounds_without_cutting_them() {
        let mut limiter = Limiter::default();
        let quiet: Wide = noise().map(|frame| frame.map(|value| i32::from(value / 2)));
        let same = quiet.map(|frame| frame.map(|value| value as i16));
        assert_eq!(limiter.apply(&quiet), same);

        let loud: Wide = core::array::from_fn(|index| {
            let value = (f64::sin(index as f64 / 48.0 * TAU) * 90_000.0) as i32;
            [value, -value]
        });
        limiter.apply(&loud);
        // Dal secondo periodo resta la forma del suono, tre volte più bassa.
        for ([left, right], [wide, _]) in limiter.apply(&loud).into_iter().zip(loud) {
            assert_eq!(left, -right);
            let expected = f64::from(wide) * 32_767.0 / 90_000.0;
            assert!((f64::from(left) - expected).abs() < 40.0);
        }
        // Poi il volume risale un po' alla volta, e alla fine del tutto.
        let first = limiter.apply(&quiet);
        assert_ne!(first, same);
        for _ in 0..300 {
            limiter.apply(&quiet);
        }
        assert_eq!(limiter.apply(&quiet), same);
        for extreme in [i32::MIN, i32::MAX] {
            limiter.apply(&[[extreme; CHANNELS]; PERIOD]);
        }
    }

    /// Ampiezza di un suono di una data frequenza dopo le regolazioni, rispetto a prima, in decibel.
    fn response(tone: Tone, frequency: f64) -> f64 {
        let mut equalizer = Equalizer::default();
        let mut peak = 0;
        for period in 0..100 {
            let mut sound: Wide = core::array::from_fn(|index| {
                let time = (period * PERIOD + index) as f64 / 48_000.0;
                [(f64::sin(time * frequency * TAU) * 5_000.0) as i32; CHANNELS]
            });
            equalizer.apply(&mut sound, tone);
            if period >= 50 {
                peak = sound.iter().flatten().copied().fold(peak, i32::max);
            }
        }
        20.0 * f64::log10(f64::from(peak) / 5_000.0)
    }

    #[test]
    fn tones_change_only_their_part_of_the_sound() {
        for level in [-12, -6, 6, 12] {
            let expected = f64::from(level);
            let near = |value: f64, wanted: f64| (value - wanted).abs() < 1.5;
            assert!(near(response(tone(level, 0), 30.0), expected));
            assert!(near(response(tone(level, 0), 10_000.0), 0.0));
            assert!(near(response(tone(0, level), 30.0), 0.0));
        }
        assert!(response(tone(0, 12), 15_000.0) > 8.0);
        assert!(response(tone(0, -12), 15_000.0) < -6.0);

        let sound = noise().map(|frame| frame.map(i32::from));
        let mut same = sound;
        let mut equalizer = Equalizer::default();
        equalizer.apply(&mut same, Tone::FLAT);
        assert_eq!(same, sound);
        // Neanche il suono più forte supera i limiti dei numeri.
        for sign in [1, -1] {
            let mut loudest = [[sign * 16 * 32_768; CHANNELS]; PERIOD];
            equalizer.apply(&mut loudest, tone(12, 12));
        }
    }

    #[test]
    fn a_sound_from_one_side_reaches_the_other_ear_later_and_weaker() {
        let mut placement = Placement::default();
        assert_eq!(placement.apply(&noise(), Position::CENTER), noise());

        let mut click = [[0; CHANNELS]; PERIOD];
        click[100] = [8_000; CHANNELS];
        for (value, near) in [(100, 1), (-100, 0)] {
            let mut placement = Placement::default();
            let _ = placement.apply(&[[0; CHANNELS]; PERIOD], position(value));
            let result = placement.apply(&click, position(value));
            for (index, frame) in result.iter().enumerate() {
                assert_eq!(frame[near], if index == 100 { 8_000 } else { 0 });
                assert_eq!(frame[1 - near], if index == 131 { 2_000 } else { 0 });
            }
        }
        // Tutto a destra si sentono ancora entrambi i canali, uniti.
        let mut placement = Placement::default();
        let sound = [[6_000, 2_000]; PERIOD];
        let _ = placement.apply(&sound, position(100));
        assert_eq!(placement.apply(&sound, position(100))[50], [1_000, 4_000]);
    }

    #[test]
    fn a_moving_sound_has_no_jumps() {
        let mut placement = Placement::default();
        let wave = |start: usize| -> Period {
            core::array::from_fn(|index| {
                let value = f64::sin((start + index) as f64 / 200.0 * TAU) * 20_000.0;
                [value as i16; CHANNELS]
            })
        };
        let mut previous = [0; CHANNELS];
        for (number, value) in [0, 100, -100, 30, 0, 0].into_iter().enumerate() {
            for frame in placement.apply(&wave(number * PERIOD), position(value)) {
                for (now, before) in frame.into_iter().zip(previous) {
                    assert!(now.abs_diff(before) < 900, "{number}");
                }
                previous = frame;
            }
        }
        assert_eq!(placement.apply(&noise(), Position::CENTER), noise());
    }
}

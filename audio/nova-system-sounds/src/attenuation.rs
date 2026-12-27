//! Correzione del volume dei file originali, che si applica mentre si sentono.

use nova_sound::Period;

/// Parti in cui si divide un campione moltiplicato.
const ONE: u64 = 1 << 32;
/// Un decibel in meno: 10^(-1/20).
const STEP: u64 = 3_827_893_632;

/// Decibel tolti a un suono. Non se ne possono aggiungere: i file arrivano già quasi al massimo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attenuation(u8);

impl Attenuation {
    /// Oltre, un suono non si sentirebbe quasi più.
    pub const MAX: u8 = 30;
    pub const NONE: Self = Self(0);

    /// Legge un numero intero di decibel, per esempio `-14`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('-')?;
        let is_number = digits.bytes().all(|byte| byte.is_ascii_digit());
        let decibels = digits.parse().ok().filter(|_| is_number)?;
        (1..=Self::MAX)
            .contains(&decibels)
            .then_some(Self(decibels))
    }

    #[must_use]
    pub fn decibels(self) -> u8 {
        self.0
    }

    pub fn apply(self, period: &mut Period) {
        if self == Self::NONE {
            return;
        }
        let factor = (0..self.0).fold(ONE, |factor, _| (factor * STEP) >> 32) as i64;
        for sample in period.iter_mut().flatten() {
            // Arrotondato al valore più vicino. Il fattore è minore di uno, quindi il risultato ci sta.
            *sample = ((i64::from(*sample) * factor + (1 << 31)) >> 32) as i16;
        }
    }
}

#[cfg(test)]
mod tests {
    use nova_sound::SILENCE;

    use super::*;

    fn apply(text: &str, sample: i16) -> i16 {
        let mut period = SILENCE;
        period[1] = [sample, 0];
        Attenuation::parse(text).unwrap().apply(&mut period);
        assert_eq!(period[0], [0; 2]);
        assert_eq!(period[1][1], 0);
        period[1][0]
    }

    #[test]
    fn samples_are_lowered_by_the_given_decibels() {
        for decibels in 1..=Attenuation::MAX {
            let text = alloc::format!("-{decibels}");
            let expected = 32_767.0 * 10f64.powf(-f64::from(decibels) / 20.0);
            assert!((f64::from(apply(&text, i16::MAX)) - expected).abs() <= 0.51);
        }
        assert_eq!(apply("-20", 10_000), 1000);
        assert_eq!(apply("-20", -10_000), -1000);
        assert_eq!(apply("-30", i16::MIN), -1036);
    }

    #[test]
    fn nothing_changes_without_a_correction() {
        let mut period = [[i16::MIN, i16::MAX]; nova_sound::PERIOD];
        let before = period;
        Attenuation::NONE.apply(&mut period);
        assert_eq!(period, before);
    }

    #[test]
    fn only_whole_reductions_are_accepted() {
        for text in [
            "", "-", "0", "-0", "7", "+7", "-+7", "--7", "-1.5", "-31", "-300", "-a",
        ] {
            assert_eq!(Attenuation::parse(text), None, "{text}");
        }
        assert_eq!(
            Attenuation::parse("-30").map(Attenuation::decibels),
            Some(30)
        );
    }
}

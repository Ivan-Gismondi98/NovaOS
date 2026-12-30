//! Volume dei suoni che lasciano il posto alla voce del lettore dello schermo.

use core::time::Duration;

use nova_audio_protocol::Volume;

use crate::Gain;
use crate::mix::ONE;

/// Un ottavo del suono: 18 decibel in meno.
const LOW: u8 = 50;
/// Passi, uno per periodo, tra il volume pieno e quello ridotto: 100 millisecondi.
const STEPS: u32 = 20;
/// Silenzio dopo il quale la voce ha finito. Le pause tra due frasi sono più brevi.
const HOLD: Duration = Duration::from_millis(500);
/// Senza suoni per questo tempo il volume cambia subito: nessuno sente il salto.
const PAUSE: Duration = Duration::from_millis(100);

/// Scende mentre la voce parla, e risale quando ha finito.
#[derive(Default)]
pub struct Lowering {
    /// Ultimo periodo della voce.
    heard: Option<Duration>,
    updated: Duration,
    /// Da zero, volume pieno, a [`STEPS`].
    step: u32,
}

impl Lowering {
    /// La voce ha inviato un periodo.
    pub fn hear(&mut self, now: Duration) {
        self.heard = Some(now);
    }

    /// Moltiplicatore alla fine del prossimo periodo.
    pub fn next(&mut self, now: Duration) -> Gain {
        let is_speaking = self
            .heard
            .is_some_and(|heard| now.saturating_sub(heard) < HOLD);
        let target = if is_speaking { STEPS } else { 0 };
        if now.saturating_sub(self.updated) >= PAUSE {
            self.step = target;
        } else if self.step < target {
            self.step += 1;
        } else if self.step > target {
            self.step -= 1;
        }
        self.updated = now;
        let low = Gain::from(Volume::new(LOW, false).unwrap_or(Volume::FULL));
        Gain(ONE - (ONE - low.0) * self.step / STEPS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_millis(5);

    fn low() -> Gain {
        Volume::new(LOW, false).unwrap().into()
    }

    #[test]
    fn sounds_make_room_and_come_back_gradually() {
        let mut lowering = Lowering::default();
        let mut now = Duration::from_secs(9);
        assert_eq!(lowering.next(now), Gain::FULL);
        let mut last = Gain::FULL;
        for period in 1..=100 {
            now += PERIOD;
            lowering.hear(now);
            let gain = lowering.next(now);
            assert!(gain.0 <= last.0 && last.0 - gain.0 <= ONE / STEPS);
            assert_eq!(gain == low(), period >= STEPS, "{period}");
            last = gain;
        }
        // Una pausa tra due frasi non basta a risalire.
        for period in 1..=200 {
            now += PERIOD;
            let gain = lowering.next(now);
            assert!(gain.0 >= last.0 && gain.0 - last.0 <= ONE / STEPS);
            assert_eq!(gain == low(), period < 100, "{period}");
            assert_eq!(gain == Gain::FULL, period >= 99 + STEPS, "{period}");
            last = gain;
        }
    }

    #[test]
    fn a_later_sound_starts_at_the_right_volume() {
        let mut lowering = Lowering::default();
        let second = Duration::from_secs(1);
        lowering.hear(second);
        // La voce parlava già da prima che partisse il suono.
        assert_eq!(lowering.next(second), low());
        // Per dieci secondi nessuno chiede suoni.
        assert_eq!(lowering.next(second * 11), Gain::FULL);
    }
}

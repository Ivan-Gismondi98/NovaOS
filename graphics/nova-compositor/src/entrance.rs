//! Comparsa graduale di finestre, menu e notifiche.

use core::time::Duration;

use nova_theme::{Effect, Milliseconds, Motion, base};

/// Punti da cui una superficie sale mentre compare.
const RISE: f32 = 12.0;

/// Stato di una superficie che sta comparendo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entrance {
    pub(crate) opacity: u8,
    /// Pixel che le mancano per arrivare al suo posto.
    pub(crate) shift: i32,
}

impl Entrance {
    /// `None` se dopo `elapsed` ha finito. `requested` è la durata con il movimento completo, `scale` il numero di pixel
    /// per punto.
    pub(crate) fn after(
        elapsed: Duration,
        requested: Milliseconds,
        motion: Motion,
        scale: f32,
    ) -> Option<Self> {
        let progress = |effect| {
            let duration = motion.duration(requested, effect);
            let duration = Duration::from_millis(duration.0.into());
            (elapsed < duration).then(|| {
                let time = elapsed.as_secs_f32() / duration.as_secs_f32();
                base::MOTION_ENTER.progress(time)
            })
        };
        let opacity = progress(Effect::Fade)?;
        let left = progress(Effect::Movement).map_or(0.0, |progress| 1.0 - progress);
        Some(Self {
            opacity: (opacity * 255.0) as u8,
            shift: libm::roundf(left * RISE * scale) as i32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(milliseconds: u64, motion: Motion) -> Option<Entrance> {
        let elapsed = Duration::from_millis(milliseconds);
        Entrance::after(elapsed, base::MOTION_BASE, motion, 1.0)
    }

    #[test]
    fn a_surface_rises_while_it_appears() {
        let start = after(0, Motion::Full).unwrap();
        assert_eq!((start.opacity, start.shift), (0, 12));
        let middle = after(50, Motion::Full).unwrap();
        assert!(middle.opacity > 0 && middle.opacity < 255 && middle.shift < 12);
        assert_eq!(after(200, Motion::Full), None);
    }

    #[test]
    fn less_motion_means_no_movement() {
        for time in 0..120 {
            assert_eq!(after(time, Motion::Reduced).unwrap().shift, 0);
        }
        assert_eq!(after(120, Motion::Reduced), None);
        assert_eq!(after(0, Motion::Off), None);
    }
}

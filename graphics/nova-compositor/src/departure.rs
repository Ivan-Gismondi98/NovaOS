//! Scomparsa graduale di ciò che si chiude, sopra a ciò che resta.

use alloc::vec::Vec;
use core::time::Duration;

use nova_theme::{Effect, Milliseconds, Motion, base};

use crate::blend::{PIXEL, mix};
use crate::{Output, Zone};

/// Ciò che si chiude, com'era sullo schermo. Non serve la memoria del programma, che può non esserci più.
pub(crate) struct Departure {
    parts: Vec<Part>,
    started: Duration,
    opacity: u8,
}

struct Part {
    zone: Zone,
    pixels: Vec<u8>,
}

impl Part {
    /// Conserva `zone` di uno schermo largo `width`. `None` se manca la memoria.
    fn new(zone: Zone, width: i32, output: &dyn Output) -> Option<Self> {
        let row = zone.width() as usize * PIXEL;
        let length = row * zone.height() as usize;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(length).ok()?;
        pixels.resize(length, 0);
        for (y, target) in (zone.top..).zip(pixels.chunks_exact_mut(row)) {
            output.read((y * width + zone.left) as usize * PIXEL, target);
        }
        Some(Self { zone, pixels })
    }
}

/// Zone separate che coprono tutte quelle indicate. Barra e dock, ai lati opposti dello schermo, restano due: conservare
/// e mescolare anche ciò che sta in mezzo costerebbe quanto lo schermo intero.
fn separate(zones: impl Iterator<Item = Zone>) -> Vec<Zone> {
    let mut separate: Vec<Zone> = Vec::new();
    for mut zone in zones {
        while let Some(index) =
            (separate.iter()).position(|other| other.intersection(zone).is_some())
        {
            zone = zone.union(separate.swap_remove(index));
        }
        separate.push(zone);
    }
    separate
}

fn duration(motion: Motion) -> Duration {
    let Milliseconds(time) = motion.duration(base::MOTION_FAST, Effect::Fade);
    Duration::from_millis(time.into())
}

impl Departure {
    /// Conserva `zones` di uno schermo largo `width`. `None` se l'utente non vuole animazioni o manca la memoria:
    /// allora si chiude tutto subito.
    pub(crate) fn new(
        zones: impl Iterator<Item = Zone>,
        width: i32,
        output: &dyn Output,
        now: Duration,
        motion: Motion,
    ) -> Option<Self> {
        if duration(motion).is_zero() {
            return None;
        }
        let parts = separate(zones).into_iter();
        let parts = parts.map(|zone| Part::new(zone, width, output));
        Some(Self {
            parts: parts.collect::<Option<_>>()?,
            started: now,
            opacity: 255,
        })
    }

    pub(crate) fn zones(&self) -> impl Iterator<Item = Zone> {
        self.parts.iter().map(|part| part.zone)
    }

    /// Falso se ha finito.
    pub(crate) fn advance(&mut self, now: Duration, motion: Motion) -> bool {
        let elapsed = now.saturating_sub(self.started);
        let duration = duration(motion);
        if elapsed >= duration {
            return false;
        }
        let progress = base::MOTION_EXIT.progress(elapsed.as_secs_f32() / duration.as_secs_f32());
        self.opacity = 255 - (progress * 255.0) as u8;
        true
    }

    /// Aggiunge ciò che resta della zona a una riga già pronta per lo schermo, che inizia alla colonna `left`.
    pub(crate) fn cover(&self, row: &mut [u8], y: i32, left: i32) {
        for part in &self.parts {
            part.cover(row, y, left, self.opacity);
        }
    }
}

impl Part {
    fn cover(&self, row: &mut [u8], y: i32, left: i32, opacity: u8) {
        let right = left + (row.len() / PIXEL) as i32;
        let (start, end) = (left.max(self.zone.left), right.min(self.zone.right));
        if !(self.zone.top..self.zone.bottom).contains(&y) || start >= end {
            return;
        }
        let bytes = |from: i32| (start - from) as usize * PIXEL..(end - from) as usize * PIXEL;
        let line = self.zone.width() as usize * PIXEL;
        let old = &self.pixels[(y - self.zone.top) as usize * line..][..line];
        mix(&mut row[bytes(left)], &old[bytes(self.zone.left)], opacity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distant_zones_stay_apart() {
        let bar = Zone::new(0, 0, 100, 5);
        let dock = Zone::new(40, 90, 60, 98);
        let zones = [bar, dock].into_iter();
        assert_eq!(separate(zones), [bar, dock]);
        // Un menu che tocca la barra si unisce a lei, e ciò che tocca entrambi unisce tutto.
        let menu = Zone::new(10, 4, 30, 20);
        let joined = Zone::new(0, 0, 100, 20);
        assert_eq!(separate([bar, dock, menu].into_iter()), [dock, joined]);
        let tall = Zone::new(50, 4, 55, 95);
        let all = Zone::new(0, 0, 100, 98);
        assert_eq!(separate([bar, dock, tall].into_iter()), [all]);
    }
}

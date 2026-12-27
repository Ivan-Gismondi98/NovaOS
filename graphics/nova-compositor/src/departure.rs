//! Scomparsa graduale di ciò che si chiude, sopra a ciò che resta.

use alloc::vec::Vec;
use core::time::Duration;

use nova_theme::{Effect, Milliseconds, Motion, base};

use crate::blend::{PIXEL, mix};
use crate::{Output, Zone};

/// Una zona dello schermo com'era prima della chiusura. Non serve la memoria del programma, che può non esserci più.
pub(crate) struct Departure {
    pub(crate) zone: Zone,
    pixels: Vec<u8>,
    started: Duration,
    opacity: u8,
}

fn duration(motion: Motion) -> Duration {
    let Milliseconds(time) = motion.duration(base::MOTION_FAST, Effect::Fade);
    Duration::from_millis(time.into())
}

impl Departure {
    /// Conserva `zone` di uno schermo largo `width`. `None` se l'utente non vuole animazioni o manca la memoria:
    /// allora si chiude tutto subito.
    pub(crate) fn new(
        zone: Zone,
        width: i32,
        output: &dyn Output,
        now: Duration,
        motion: Motion,
    ) -> Option<Self> {
        if duration(motion).is_zero() {
            return None;
        }
        let row = zone.width() as usize * PIXEL;
        let length = row * zone.height() as usize;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(length).ok()?;
        pixels.resize(length, 0);
        for (y, target) in (zone.top..).zip(pixels.chunks_exact_mut(row)) {
            output.read((y * width + zone.left) as usize * PIXEL, target);
        }
        Some(Self {
            zone,
            pixels,
            started: now,
            opacity: 255,
        })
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
        let right = left + (row.len() / PIXEL) as i32;
        let (start, end) = (left.max(self.zone.left), right.min(self.zone.right));
        if !(self.zone.top..self.zone.bottom).contains(&y) || start >= end {
            return;
        }
        let bytes = |from: i32| (start - from) as usize * PIXEL..(end - from) as usize * PIXEL;
        let line = self.zone.width() as usize * PIXEL;
        let old = &self.pixels[(y - self.zone.top) as usize * line..][..line];
        mix(
            &mut row[bytes(left)],
            &old[bytes(self.zone.left)],
            self.opacity,
        );
    }
}

//! Scrittura nell'immagine del firmware.

use core::marker::PhantomData;
use core::ptr::NonNull;

use nova_rt::ScreenMode;
use nova_screen::{Bits, Colors, PIXEL};

/// Immagine visibile.
pub(crate) struct Video {
    start: NonNull<u8>,
    size: [u32; 2],
    pitch: usize,
    colors: Colors,
    _marker: PhantomData<*mut u8>,
}

impl Video {
    /// # Safety
    ///
    /// Le righe descritte da `mode` devono essere scrivibili da `start` finché esiste il
    /// valore, e nessun riferimento Rust può indicarle.
    ///
    /// # Panics
    ///
    /// Se un punto non è allineato.
    pub(crate) unsafe fn new(start: NonNull<u8>, mode: &ScreenMode) -> Self {
        assert!(
            start.addr().get().is_multiple_of(PIXEL) && mode.pitch.is_multiple_of(PIXEL as u32),
            "punti non allineati"
        );
        Self {
            start,
            size: [mode.width, mode.height],
            pitch: mode.pitch as usize,
            colors: Colors(mode.colors.map(|color| Bits {
                size: color.size,
                shift: color.shift,
            })),
            _marker: PhantomData,
        }
    }

    pub(crate) fn size(&self) -> [u32; 2] {
        self.size
    }

    /// Scrive punti consecutivi di una riga.
    pub(crate) fn write(&mut self, x: u32, y: u32, points: &[[u8; PIXEL]]) {
        let is_common = self.colors == Colors::COMMON;
        for (index, point) in points.iter().enumerate() {
            let value = if is_common {
                u32::from_le_bytes(*point)
            } else {
                self.colors.convert(*point)
            };
            self.set(x as usize + index, y as usize, value);
        }
    }

    /// Annerisce lo schermo, tranne un rettangolo dall'angolo in alto a sinistra.
    pub(crate) fn clear(&mut self, [width, height]: [u32; 2]) {
        for y in 0..self.size[1] {
            let first = if y < height { width } else { 0 };
            for x in first..self.size[0] {
                self.set(x as usize, y as usize, 0);
            }
        }
    }

    fn set(&mut self, x: usize, y: usize, value: u32) {
        assert!(
            x < self.size[0] as usize && y < self.size[1] as usize,
            "punto fuori dallo schermo"
        );
        let point = self.start.as_ptr().wrapping_add(y * self.pitch + x * PIXEL);
        // SAFETY: il punto è nello schermo, quindi nella memoria garantita a `new`.
        unsafe { point.cast::<u32>().write_volatile(value) };
    }
}

//! Framebuffer lineare facoltativo.

use crate::memory::{MemoryMap, PhysRange};
use crate::raw::{RawColorMask, RawFramebuffer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramebufferError {
    /// Larghezza o altezza nulla, oppure righe più corte dei pixel che contengono.
    Geometry,
    /// Formato diverso da 32 bit per pixel.
    Depth(u16),
    /// Colori assenti, fuori dal pixel o sovrapposti.
    Colors,
    /// Area oltre i limiti o sovrapposta a memoria assegnabile.
    Range,
}

/// Posizione di un colore nel pixel, in bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorMask {
    pub size: u8,
    pub shift: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Framebuffer {
    pub range: PhysRange,
    pub width: u32,
    pub height: u32,
    /// Byte tra l'inizio di una riga e la successiva.
    pub pitch: u32,
    pub red: ColorMask,
    pub green: ColorMask,
    pub blue: ColorMask,
}

impl Framebuffer {
    pub(crate) fn new(
        raw: &RawFramebuffer,
        memory: MemoryMap<'_>,
    ) -> Result<Self, FramebufferError> {
        if raw.bits_per_pixel != 32 {
            return Err(FramebufferError::Depth(raw.bits_per_pixel));
        }
        if raw.width == 0 || raw.height == 0 || u64::from(raw.pitch) < u64::from(raw.width) * 4 {
            return Err(FramebufferError::Geometry);
        }

        let mut used = 0;
        for color in [raw.red, raw.green, raw.blue] {
            let bits = bits(color).ok_or(FramebufferError::Colors)?;
            if used & bits != 0 {
                return Err(FramebufferError::Colors);
            }
            used |= bits;
        }

        // Il prodotto di due valori a 32 bit entra sempre in 64 bit.
        let length = u64::from(raw.pitch) * u64::from(raw.height);
        let range = PhysRange::new(raw.physical_base, length)
            .filter(|range| !memory.touches_assignable(*range))
            .ok_or(FramebufferError::Range)?;

        let mask = |raw: RawColorMask| ColorMask {
            size: raw.size,
            shift: raw.shift,
        };
        Ok(Self {
            range,
            width: raw.width,
            height: raw.height,
            pitch: raw.pitch,
            red: mask(raw.red),
            green: mask(raw.green),
            blue: mask(raw.blue),
        })
    }
}

/// Bit occupati da un colore in un pixel a 32 bit.
fn bits(mask: RawColorMask) -> Option<u64> {
    let end = mask.size.checked_add(mask.shift)?;
    (mask.size > 0 && end <= 32).then(|| ((1 << mask.size) - 1) << mask.shift)
}

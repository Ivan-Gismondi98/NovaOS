//! Accesso ai registri della scheda.

use core::ops::RangeInclusive;

use crate::Failure;

/// Registri della scheda. Le prove ne usano una simulata.
pub trait Bus {
    fn read8(&mut self, offset: u16) -> u8;
    fn read16(&mut self, offset: u16) -> u16;
    fn read32(&mut self, offset: u16) -> u32;
    fn write8(&mut self, offset: u16, value: u8);
    fn write16(&mut self, offset: u16, value: u16);
    fn write32(&mut self, offset: u16, value: u32);
    /// Attende almeno il tempo indicato, in microsecondi.
    fn pause(&mut self, microseconds: u32);
}

/// Maschera con i bit da `range.start()` a `range.end()`.
pub(crate) const fn bits(range: RangeInclusive<u32>) -> u32 {
    let (first, last) = (*range.start(), *range.end());
    (u32::MAX >> (31 - last)) & (u32::MAX << first)
}

/// Modifiche di una parte di un registro.
pub(crate) trait Access: Bus {
    /// Cambia un registro di 8 bit: toglie i bit di `clear` e poi mette quelli di `set`.
    fn change8(&mut self, offset: u16, clear: u8, set: u8) {
        let value = self.read8(offset);
        self.write8(offset, value & !clear | set);
    }

    /// Come [`Self::change8`], per 32 bit.
    fn change32(&mut self, offset: u16, clear: u32, set: u32) {
        let value = self.read32(offset);
        self.write32(offset, value & !clear | set);
    }

    /// Scrive `value` nei bit consecutivi indicati da `mask`.
    fn field(&mut self, offset: u16, mask: u32, value: u32) {
        self.change32(offset, mask, value << mask.trailing_zeros() & mask);
    }

    /// Attende che i bit di `mask` valgano `value`, leggendo ogni 10 microsecondi per 10 millisecondi.
    fn wait32(&mut self, offset: u16, mask: u32, value: u32) -> Result<(), Failure> {
        for _ in 0..1000 {
            if self.read32(offset) & mask == value {
                return Ok(());
            }
            self.pause(10);
        }
        Err(Failure("un registro della scheda non cambia in tempo"))
    }
}

impl<B: Bus> Access for B {}

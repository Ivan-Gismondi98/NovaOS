//! Indirizzi per le regioni di un dispositivo collegato a computer acceso, che il firmware non ha visto.

use core::ops::Range;

use crate::{Address, Configuration, Kind, Measured, measure, register};

/// Le regioni non stanno nello spazio riservato all'alloggiamento.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoRoom;

/// Distanza minima tra due regioni: una pagina può andare a un programma solo se è di un dispositivo solo.
const PAGE: u64 = 4096;
/// Funzioni di un dispositivo, per le regioni di ciascuna.
const MAX_REGIONS: usize = 8 * 6;

/// Aree di memoria che un collegamento inoltra al bus oltre, scelte dal firmware.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Windows {
    ordinary: Range<u64>,
    /// Il collegamento può leggerla in anticipo.
    prefetchable: Range<u64>,
}

impl Windows {
    pub fn read(configuration: &mut impl Configuration, bridge: Address) -> Self {
        const MEMORY: u16 = 0x20;
        const PREFETCHABLE: u16 = 0x24;
        const UPPER_START: u16 = 0x28;
        const UPPER_END: u16 = 0x2c;
        const IS_WIDE: u32 = 1;
        let range = |value: u32, upper: [u32; 2]| {
            let [start_high, end_high] = upper.map(|part| u64::from(part) << 32);
            let start = start_high | u64::from(value & 0xfff0) << 16;
            let last = end_high | u64::from(value & 0xfff0_0000) | 0xf_ffff;
            // Un'area chiusa inizia dopo la propria fine. Una che inizia da zero non è mai stata impostata, e tutti uno
            // indicano un collegamento assente.
            if value == u32::MAX || start == 0 || last <= start || last == u64::MAX {
                0..0
            } else {
                start..last + 1
            }
        };
        let ordinary = range(configuration.read(bridge, MEMORY), [0; 2]);
        let value = configuration.read(bridge, PREFETCHABLE);
        let upper = if value & IS_WIDE != 0 {
            [UPPER_START, UPPER_END].map(|offset| configuration.read(bridge, offset))
        } else {
            [0; 2]
        };
        Self {
            ordinary,
            prefetchable: range(value, upper),
        }
    }

    /// Assegna un indirizzo a tutte le regioni delle funzioni indicate, che non devono essere in uso e devono essere
    /// tutte quelle oltre il collegamento.
    pub fn place(
        &self,
        configuration: &mut impl Configuration,
        functions: impl Iterator<Item = Address>,
    ) -> Result<(), NoRoom> {
        let mut requests = [None; MAX_REGIONS];
        let mut count = 0;
        for address in functions {
            let (measured, _) = measure(configuration, address, Kind::Device);
            for (index, region) in measured.into_iter().enumerate() {
                let Some(region) = region.filter(|region| region.length != 0) else {
                    continue;
                };
                if !region.length.is_power_of_two() || count == MAX_REGIONS {
                    return Err(NoRoom);
                }
                requests[count] = Some((address, index as u16, region));
                count += 1;
            }
        }
        let requests = &mut requests[..count];
        // Dalla più grande, così l'allineamento non lascia spazi vuoti.
        requests.sort_unstable_by_key(|request| {
            let length = request.map_or(0, |(_, _, region)| region.length);
            core::cmp::Reverse(length)
        });
        let mut free = self.clone();
        for (address, index, region) in requests.iter().flatten() {
            let start = free.take(region).ok_or(NoRoom)?;
            let offset = register::REGIONS + 4 * index;
            configuration.write(*address, offset, start as u32);
            if region.is_wide {
                configuration.write(*address, offset + 4, (start >> 32) as u32);
            }
        }
        Ok(())
    }

    fn take(&mut self, region: &Measured) -> Option<u64> {
        let limit = if region.is_wide { u64::MAX } else { 1 << 32 };
        let take = |window: &mut Range<u64>| {
            let start = window
                .start
                .checked_next_multiple_of(region.length.max(PAGE))?;
            let end = start.checked_add(region.length)?;
            if end > window.end || end > limit {
                return None;
            }
            window.start = end.checked_next_multiple_of(PAGE)?;
            Some(start)
        };
        let preferred = if region.is_prefetchable {
            take(&mut self.prefetchable)
        } else {
            None
        };
        preferred.or_else(|| take(&mut self.ordinary))
    }
}

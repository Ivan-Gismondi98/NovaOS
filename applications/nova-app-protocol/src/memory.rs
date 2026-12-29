//! Quando la memoria di una sessione sta finendo.

use core::ops::RangeInclusive;

/// Memoria ancora libera, rispetto a quella che la sessione può usare.
///
/// Un livello peggiora e migliora a soglie diverse, così chi oscilla attorno a una di loro non lo cambia di continuo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum MemoryLevel {
    #[default]
    Normal,
    /// Meno del 15% libero.
    Scarce,
    /// Meno del 7% libero.
    AlmostFull,
}

/// Arriva alla scrivania, senza essere richiesto, quando la memoria è quasi piena anche dopo che le applicazioni hanno
/// liberato ciò che potevano.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryAlert {
    /// Numeri delle applicazioni che ne usano di più, dalla prima. Quelli assenti sono zero.
    pub heaviest: [u32; 2],
}

impl MemoryAlert {
    pub const KIND: u32 = 202;
    pub const LENGTH: usize = 8;

    #[must_use]
    pub fn encode(self) -> [u8; Self::LENGTH] {
        let [first, second] = self.heaviest;
        (u64::from(first) | u64::from(second) << 32).to_le_bytes()
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        let data = data.try_into().ok().filter(|_| kind == Self::KIND)?;
        let both = u64::from_le_bytes(data);
        Some(Self {
            heaviest: [both as u32, (both >> 32) as u32],
        })
    }
}

/// Percentuali libere sotto cui si passa al livello seguente.
const WORSE: [u64; 2] = [15, 7];
/// Punti in più che servono per tornare indietro.
const MARGIN: u64 = 5;

/// Pagine in uso quando ne resta libera questa percentuale, arrotondata per eccesso.
fn used(limit: u64, free_percent: u64) -> u64 {
    limit - (u128::from(limit) * u128::from(free_percent)).div_ceil(100) as u64
}

impl MemoryLevel {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Scarce, Self::AlmostFull];

    /// Pagine in uso con cui il livello resta questo, su `limit`.
    #[must_use]
    pub fn range(self, limit: u64) -> RangeInclusive<u64> {
        let [scarce, full] = WORSE.map(|percent| used(limit, percent));
        let [normal, better] = WORSE.map(|percent| used(limit, percent + MARGIN) + 1);
        match self {
            Self::Normal => 0..=scarce,
            Self::Scarce => normal..=full,
            Self::AlmostFull => better..=u64::MAX,
        }
    }

    /// Livello con queste pagine in uso, dopo questo.
    #[must_use]
    pub fn next(self, pages: u64, limit: u64) -> Self {
        let range = self.range(limit);
        let next = if pages > *range.end() {
            Self::ALL.get(self as usize + 1)
        } else if pages < *range.start() {
            (self as usize)
                .checked_sub(1)
                .map(|index| &Self::ALL[index])
        } else {
            None
        };
        // Può saltarne uno: gli intervalli vicini si sovrappongono, quindi non torna mai indietro.
        next.map_or(self, |next| next.next(pages, limit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_level_changes_only_when_the_memory_really_does() {
        use MemoryLevel::{AlmostFull, Normal, Scarce};
        let mut level = Normal;
        for (pages, expected) in [
            (0, Normal),
            (850, Normal),
            (851, Scarce),
            (850, Scarce),
            (801, Scarce),
            (800, Normal),
            (930, Scarce),
            (931, AlmostFull),
            (900, AlmostFull),
            (881, AlmostFull),
            (880, Scarce),
            (1000, AlmostFull),
            (3, Normal),
            (1000, AlmostFull),
            (0, Normal),
        ] {
            level = level.next(pages, 1000);
            assert_eq!(level, expected, "{pages}");
            assert!(level.range(1000).contains(&pages), "{pages}");
        }
    }

    #[test]
    fn alerts_survive_the_round_trip() {
        for heaviest in [[0, 0], [7, 0], [u32::MAX, 3]] {
            let alert = MemoryAlert { heaviest };
            assert_eq!(MemoryAlert::decode(202, &alert.encode()), Some(alert));
        }
        assert_eq!(MemoryAlert::decode(200, &[0; 8]), None);
        assert_eq!(MemoryAlert::decode(202, &[0; 9]), None);
    }

    #[test]
    fn every_limit_has_a_level() {
        for limit in (0..40).chain([u64::MAX - 1, u64::MAX]) {
            for level in MemoryLevel::ALL {
                for pages in [0, limit / 2, limit - limit / 10, limit] {
                    let next = level.next(pages, limit);
                    assert!(next.range(limit).contains(&pages), "{pages} su {limit}");
                }
            }
        }
    }
}

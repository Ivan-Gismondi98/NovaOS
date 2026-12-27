//! Regole del caricatore di NOVA OS.
//!
//! Il programma UEFI `nova-boot-loader` legge i file e parla con il firmware; qui sta tutto ciò che si può
//! provare su Linux: la configurazione, la copia del kernel, la mappa della memoria e le tabelle di
//! pagina iniziali. Il crate non accede direttamente alla memoria.

#![no_std]
#![forbid(unsafe_code)]

mod config;
mod date;
mod regions;
mod tables;

pub use config::{Config, ConfigError};
pub use date::{Date, seconds};
use nova_elf::Program;
pub use regions::{Descriptor, KERNEL_MEMORY, add_regions, memory_kind, screen_region};
pub use tables::{Access, Pages, TableError, Tables};

pub const PAGE_SIZE: u64 = nova_boot_protocol::PAGE_SIZE;

/// Indirizzo assegnato dal linker all'inizio del kernel, vedere `kernel/nova-kernel/x86_64.ld`.
pub const LINKED_BASE: u64 = 0xffff_ffff_8000_0000;
/// Inizio più basso della mappa diretta.
const LOWEST_MAP: u64 = 0xffff_8000_0000_0000;

/// Indirizzi virtuali scelti per un avvio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub kernel: u64,
    /// Scostamento della mappa diretta.
    pub direct_map: u64,
}

impl Placement {
    /// Posizione sempre uguale, quella dei simboli di debug.
    pub const FIXED: Self = Self {
        kernel: LINKED_BASE,
        direct_map: LOWEST_MAP,
    };

    /// Posizione che dipende da un numero casuale: il kernel in uno di 262144 punti entro 1 GiB, la mappa
    /// diretta in uno di 65536 entro 64 TiB.
    #[must_use]
    pub fn random(number: u64) -> Self {
        const POSITIONS: u64 = 1 << 18;
        const MAPS: u64 = 1 << 16;
        const MAP_STEP: u64 = 1 << 30;
        Self {
            kernel: LINKED_BASE + number % POSITIONS * PAGE_SIZE,
            direct_map: LOWEST_MAP + (number >> 32) % MAPS * MAP_STEP,
        }
    }
}

/// Copia il kernel in `target`, che deve essere azzerata, e ne corregge gli indirizzi per eseguirlo da
/// `base`. Falso se `target` è più corta del kernel.
#[must_use]
pub fn load(kernel: &Program<'_>, target: &mut [u8], base: u64) -> bool {
    for segment in kernel.segments() {
        let start = segment.address as usize;
        let Some(part) = target.get_mut(start..start + segment.data.len()) else {
            return false;
        };
        part.copy_from_slice(segment.data);
    }
    kernel.relocations().all(|(position, value)| {
        let start = position as usize;
        let part = target.get_mut(start..start + 8);
        part.map(|part| part.copy_from_slice(&base.wrapping_add(value).to_le_bytes()))
            .is_some()
    })
}

#[cfg(test)]
mod tests;

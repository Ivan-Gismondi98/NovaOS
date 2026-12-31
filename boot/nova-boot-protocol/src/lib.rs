//! Protocollo di avvio di NOVA OS.
//!
//! [`RawBootInfo`] è la struttura consegnata al kernel: dimensione fissa, soli numeri, nessun
//! puntatore. Il suo contenuto non è affidabile finché [`RawBootInfo::validate`] non lo accetta;
//! da lì in poi il kernel usa soltanto [`BootInfo`].
//!
//! Le parti indispensabili (versione, mappa della memoria, posizione del kernel) fanno fallire la
//! validazione. Quelle facoltative (framebuffer, ACPI, moduli, parametri) si controllano una per
//! una: se non sono valide, il kernel le ignora e prosegue.
//!
//! Il contratto completo è in `docs/boot/protocollo-di-avvio.md`.

#![no_std]
#![forbid(unsafe_code)]

mod acpi;
mod framebuffer;
mod memory;
mod raw;
pub mod secure_boot;

use core::time::Duration;

pub use acpi::{Rsdp, RsdpError};
pub use framebuffer::{ColorMask, Framebuffer, FramebufferError};
pub use memory::{MapError, MemoryMap, PhysRange, Region, RegionKind};
pub use raw::{RawBootInfo, RawColorMask, RawFramebuffer, RawModule, RawRegion};

/// Primi otto byte della struttura.
pub const MAGIC: u64 = u64::from_le_bytes(*b"NOVABOOT");
/// Cambia a ogni modifica della struttura: non c'è compatibilità tra versioni diverse.
pub const VERSION: u32 = 4;

pub const MAX_REGIONS: usize = 256;
pub const MAX_MODULES: usize = 16;
pub const MAX_MODULE_NAME: usize = 32;
pub const MAX_COMMAND_LINE: usize = 256;

pub const PAGE_SIZE: u64 = 4096;
/// Limite degli indirizzi fisici di x86-64 e di ARM64: 52 bit.
pub const PHYSICAL_LIMIT: u64 = 1 << 52;
/// Inizio della metà superiore dello spazio virtuale con pagine a quattro livelli.
#[cfg(not(target_arch = "aarch64"))]
const HIGHER_HALF: u64 = 0xffff_8000_0000_0000;
/// Come sopra: su ARM64 ogni metà ha 48 bit invece di 47.
#[cfg(target_arch = "aarch64")]
const HIGHER_HALF: u64 = 0xffff_0000_0000_0000;

/// Motivo per cui il kernel non può usare i dati di avvio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootError {
    Magic,
    Version(u32),
    Size(u32),
    Map(MapError),
    DirectMap,
    Kernel,
}

/// Motivo per cui un dato facoltativo viene ignorato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionalError {
    /// Numero di elementi o lunghezza oltre il massimo.
    TooMany,
    /// Area vuota, non allineata, oltre i limiti o di tipo inatteso nella mappa.
    Range,
    /// Due moduli occupano la stessa memoria.
    Overlap,
    /// Testo con caratteri diversi da quelli ASCII stampabili.
    Text,
}

/// Posizione del kernel in memoria.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KernelImage {
    pub physical: PhysRange,
    pub virtual_base: u64,
}

/// File caricato dal loader insieme al kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Module<'a> {
    pub name: &'a str,
    pub range: PhysRange,
}

/// Dati di avvio le cui parti indispensabili sono state controllate.
#[derive(Clone, Copy)]
pub struct BootInfo<'a> {
    raw: &'a RawBootInfo,
    memory: MemoryMap<'a>,
    kernel: KernelImage,
}

impl RawBootInfo {
    /// Schermo descritto dal loader, per segnalare un errore anche quando il resto non è valido. Controlla solo che la
    /// descrizione sia coerente. Va raggiunto tramite la mappa del loader, a [`Self::direct_map_offset`].
    #[must_use]
    pub fn screen(&self) -> Option<Framebuffer> {
        if self.framebuffer.physical_base == 0 || self.direct_map_offset < HIGHER_HALF {
            return None;
        }
        Framebuffer::new(&self.framebuffer, MemoryMap::EMPTY).ok()
    }

    pub fn validate(&self) -> Result<BootInfo<'_>, BootError> {
        if self.magic != MAGIC {
            return Err(BootError::Magic);
        }
        if self.version != VERSION {
            return Err(BootError::Version(self.version));
        }
        if self.size != Self::SIZE {
            return Err(BootError::Size(self.size));
        }

        let regions = usize::try_from(self.region_count)
            .ok()
            .and_then(|count| self.regions.get(..count))
            .ok_or(BootError::Map(MapError::TooMany))?;
        let memory = MemoryMap::new(regions).map_err(BootError::Map)?;

        // Ogni indirizzo fisico deve restare rappresentabile dopo aver sommato lo scostamento.
        if self.direct_map_offset < HIGHER_HALF
            || !self.direct_map_offset.is_multiple_of(PAGE_SIZE)
            || self.direct_map_offset.checked_add(memory.end()).is_none()
        {
            return Err(BootError::DirectMap);
        }

        let physical = PhysRange::new(self.kernel_physical_base, self.kernel_size)
            .filter(|range| range.start().is_multiple_of(PAGE_SIZE))
            .filter(|range| memory.contains(*range, |kind| kind == RegionKind::KernelAndModules))
            .ok_or(BootError::Kernel)?;
        if self.kernel_virtual_base < HIGHER_HALF
            || !self.kernel_virtual_base.is_multiple_of(PAGE_SIZE)
            || self
                .kernel_virtual_base
                .checked_add(self.kernel_size)
                .is_none()
        {
            return Err(BootError::Kernel);
        }

        Ok(BootInfo {
            raw: self,
            memory,
            kernel: KernelImage {
                physical,
                virtual_base: self.kernel_virtual_base,
            },
        })
    }
}

impl<'a> BootInfo<'a> {
    /// Data dell'avvio, dal 1970. Assente se manca o non è verosimile: non prima di questo progetto e
    /// non oltre ciò che il kernel sa contare in nanosecondi.
    #[must_use]
    pub fn date(&self) -> Option<Duration> {
        const START_OF_2025: u64 = 1_735_689_600;
        const START_OF_2500: u64 = 16_725_225_600;
        u64::try_from(self.raw.date)
            .ok()
            .filter(|seconds| (START_OF_2025..START_OF_2500).contains(seconds))
            .map(Duration::from_secs)
    }

    /// Partizione da cui viene il kernel, nella forma usata sul disco.
    #[must_use]
    pub fn boot_partition(&self) -> Option<[u8; 16]> {
        Some(self.raw.boot_partition).filter(|id| *id != [0; 16])
    }

    /// Vero se il firmware impone Secure Boot, falso se non lo fa. Assente se chi ha caricato il kernel non lo sa.
    #[must_use]
    pub fn secure_boot(&self) -> Option<bool> {
        secure_boot::from_number(self.raw.secure_boot)
    }

    /// Falso se il computer è partito con il firmware tradizionale, precedente all'UEFI.
    #[must_use]
    pub fn has_uefi(&self) -> bool {
        self.raw.secure_boot != secure_boot::WITHOUT_UEFI
    }

    #[must_use]
    pub fn memory(&self) -> MemoryMap<'a> {
        self.memory
    }

    #[must_use]
    pub fn kernel(&self) -> KernelImage {
        self.kernel
    }

    /// Valore da sommare a un indirizzo fisico per leggerlo tramite la mappa diretta.
    /// La mappa copre solo le aree per cui [`RegionKind::is_direct_mapped`] è vero.
    #[must_use]
    pub fn direct_map_offset(&self) -> u64 {
        self.raw.direct_map_offset
    }

    /// Framebuffer lineare, se il loader ne ha fornito uno.
    pub fn framebuffer(&self) -> Result<Option<Framebuffer>, FramebufferError> {
        let raw = &self.raw.framebuffer;
        if raw.physical_base == 0 {
            return Ok(None);
        }
        Framebuffer::new(raw, self.memory).map(Some)
    }

    /// Memoria che contiene la tabella ACPI RSDP, da leggere e passare a [`Rsdp::parse`].
    ///
    /// È lunga quanto la versione estesa della tabella, o meno se l'area del firmware finisce
    /// prima.
    pub fn rsdp(&self) -> Result<Option<PhysRange>, OptionalError> {
        let base = self.raw.rsdp_physical;
        if base == 0 {
            return Ok(None);
        }
        let range = |length: usize| {
            PhysRange::new(base, length as u64).filter(|range| {
                self.memory
                    .contains(*range, RegionKind::holds_firmware_tables)
            })
        };
        range(acpi::EXTENDED)
            .or_else(|| range(acpi::SHORT))
            .map(Some)
            .ok_or(OptionalError::Range)
    }

    /// Moduli caricati dal loader. Un solo modulo non valido li esclude tutti.
    pub fn modules(&self) -> Result<impl Iterator<Item = Module<'a>> + use<'a>, OptionalError> {
        let raw = self.raw;
        let modules = usize::try_from(raw.module_count)
            .ok()
            .and_then(|count| raw.modules.get(..count))
            .ok_or(OptionalError::TooMany)?;
        for (index, module) in modules.iter().enumerate() {
            let module = self.module(module)?;
            let overlaps = |range: PhysRange| range.overlaps(module.range);
            if overlaps(self.kernel.physical)
                || modules[..index]
                    .iter()
                    .filter_map(|other| PhysRange::new(other.physical_base, other.length))
                    .any(overlaps)
            {
                return Err(OptionalError::Overlap);
            }
        }
        let info = *self;
        Ok(modules
            .iter()
            .filter_map(move |module| info.module(module).ok()))
    }

    /// Parametri di avvio, vuoti se non ce ne sono.
    pub fn command_line(&self) -> Result<&'a str, OptionalError> {
        let length =
            usize::try_from(self.raw.command_line_length).map_err(|_| OptionalError::TooMany)?;
        printable(
            self.raw
                .command_line
                .get(..length)
                .ok_or(OptionalError::TooMany)?,
        )
    }

    fn module(&self, raw: &'a RawModule) -> Result<Module<'a>, OptionalError> {
        let range = PhysRange::new(raw.physical_base, raw.length)
            .filter(|range| range.start().is_multiple_of(PAGE_SIZE))
            .filter(|range| {
                self.memory
                    .contains(*range, |kind| kind == RegionKind::KernelAndModules)
            })
            .ok_or(OptionalError::Range)?;
        let length = raw
            .name
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(MAX_MODULE_NAME);
        Ok(Module {
            name: printable(&raw.name[..length])?,
            range,
        })
    }
}

/// Il testo finisce nei log: i caratteri di controllo potrebbero alterarli.
fn printable(bytes: &[u8]) -> Result<&str, OptionalError> {
    if !bytes.iter().all(|byte| matches!(byte, b' '..=b'~')) {
        return Err(OptionalError::Text);
    }
    core::str::from_utf8(bytes).map_err(|_| OptionalError::Text)
}

#[cfg(test)]
mod tests;

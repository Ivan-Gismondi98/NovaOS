//! Struttura in memoria del protocollo, così come la consegna il loader.
//!
//! I campi sono interi e non enumerazioni: un valore sconosciuto deve poter essere letto e
//! rifiutato. Le strutture non contengono spazi impliciti, come verificano i test.

use crate::{MAGIC, MAX_COMMAND_LINE, MAX_MODULE_NAME, MAX_MODULES, MAX_REGIONS, VERSION};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RawBootInfo {
    pub magic: u64,
    pub version: u32,
    /// Dimensione in byte dell'intera struttura.
    pub size: u32,
    pub direct_map_offset: u64,
    pub kernel_physical_base: u64,
    pub kernel_virtual_base: u64,
    pub kernel_size: u64,
    /// Zero se il firmware non fornisce tabelle ACPI.
    pub rsdp_physical: u64,
    /// Secondi dal 1970 all'avvio, zero se il loader non li conosce.
    pub date: i64,
    /// Identificatore GPT della partizione da cui viene il kernel, zero se non è noto.
    pub boot_partition: [u8; 16],
    pub framebuffer: RawFramebuffer,
    pub region_count: u32,
    pub module_count: u32,
    pub command_line_length: u32,
    /// Vedere [`secure_boot::number`](crate::secure_boot::number).
    pub secure_boot: u32,
    pub regions: [RawRegion; MAX_REGIONS],
    pub modules: [RawModule; MAX_MODULES],
    pub command_line: [u8; MAX_COMMAND_LINE],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RawRegion {
    pub base: u64,
    pub length: u64,
    /// Valore di [`RegionKind`](crate::RegionKind).
    pub kind: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RawModule {
    pub physical_base: u64,
    pub length: u64,
    /// Testo ASCII, seguito da zeri se è più corto del campo.
    pub name: [u8; MAX_MODULE_NAME],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RawFramebuffer {
    /// Zero se non c'è un framebuffer.
    pub physical_base: u64,
    pub width: u32,
    pub height: u32,
    /// Byte tra l'inizio di una riga e la successiva.
    pub pitch: u32,
    pub bits_per_pixel: u16,
    pub red: RawColorMask,
    pub green: RawColorMask,
    pub blue: RawColorMask,
}

/// Posizione di un colore nel pixel, in bit.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RawColorMask {
    pub size: u8,
    pub shift: u8,
}

impl RawBootInfo {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "la struttura occupa pochi KiB, come verifica un test"
    )]
    pub(crate) const SIZE: u32 = size_of::<Self>() as u32;

    /// Struttura con la sola intestazione, da completare.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            magic: MAGIC,
            version: VERSION,
            size: Self::SIZE,
            direct_map_offset: 0,
            kernel_physical_base: 0,
            kernel_virtual_base: 0,
            kernel_size: 0,
            rsdp_physical: 0,
            date: 0,
            boot_partition: [0; 16],
            framebuffer: RawFramebuffer::default(),
            region_count: 0,
            module_count: 0,
            command_line_length: 0,
            secure_boot: 0,
            regions: [RawRegion::default(); MAX_REGIONS],
            modules: [RawModule::default(); MAX_MODULES],
            command_line: [0; MAX_COMMAND_LINE],
        }
    }
}

//! Tabelle di pagina, fine dei servizi del firmware e passaggio al kernel.

use core::arch::asm;
use core::arch::x86_64::__cpuid;

use nova_boot_protocol::RawBootInfo;
use nova_elf::Program;
use nova_loader::{
    Access, Descriptor, PAGE_SIZE, Pages, Tables, add_regions, memory_kind, screen_region,
};
use uefi::boot::{self, MemoryType};
use uefi::mem::memory_map::MemoryMap;

use crate::Never;
use crate::files::{Memory, allocate};

/// Byte della memoria fisica descritta da una tabella principale: oltre non si possono creare tabelle.
const MAX_MEMORY: u64 = 64 << 40;

/// Vero se il processore può impedire l'esecuzione dei dati e usa tabelle a quattro livelli.
pub(crate) fn is_supported() -> bool {
    const FIVE_LEVELS: u64 = 1 << 12;
    const NO_EXECUTE: u32 = 1 << 20;
    let control: u64;
    // SAFETY: legge soltanto un registro del processore, permesso ai programmi UEFI.
    unsafe { asm!("mov {}, cr4", out(reg) control, options(nomem, nostack, preserves_flags)) };
    control & FIVE_LEVELS == 0 && __cpuid(0x8000_0001).edx & NO_EXECUTE != 0
}

struct Firmware;

impl Pages for Firmware {
    fn allocate(&mut self) -> Option<u64> {
        let page = allocate(PAGE_SIZE as usize, Memory::Loader).ok()?;
        Some(page.as_mut_ptr().expose_provenance() as u64)
    }

    fn read(&self, page: u64, entry: u64) -> u64 {
        // SAFETY: `Tables` passa solo tabelle ottenute da `allocate` o già in uso, che il firmware rende
        // accessibili allo stesso indirizzo, e voci inferiori a 512.
        unsafe { pointer(page, entry).read_volatile() }
    }

    fn write(&mut self, page: u64, entry: u64, value: u64) {
        // SAFETY: come in `read`. `Tables` scrive solo in tabelle ottenute da `allocate`.
        unsafe { pointer(page, entry).write_volatile(value) }
    }
}

fn pointer(page: u64, entry: u64) -> *mut u64 {
    core::ptr::with_exposed_provenance_mut((page + entry * 8) as usize)
}

/// Avvia il kernel, già in memoria. Se ritorna non è cambiato nulla.
pub(crate) fn start(mut info: RawBootInfo, kernel: &Program<'_>) -> Result<Never, &'static str> {
    const NO_MEMORY: &str = "memoria insufficiente";
    const TABLES: &str = "tabelle di pagina non create";

    // Allocata prima che la mappa della memoria sia definitiva.
    let place = allocate(size_of::<RawBootInfo>(), Memory::Loader).map_err(|_| NO_MEMORY)?;
    let place = place.as_mut_ptr().cast::<RawBootInfo>();
    let root = create_tables(&info, kernel).map_err(|_| TABLES)?;
    let entry = info.kernel_virtual_base + kernel.entry;

    // SAFETY: nessun protocollo è più aperto e da qui in poi non si usa più il firmware.
    let map = unsafe { boot::exit_boot_services(Some(MemoryType::LOADER_DATA)) };
    add_regions(&mut info, map.entries().map(descriptor));
    let address = info.direct_map_offset + place.expose_provenance() as u64;
    // SAFETY: `place` è allineato a una pagina, abbastanza grande e di uso esclusivo.
    unsafe { place.write(info) };

    // SAFETY: le nuove tabelle contengono questo codice allo stesso indirizzo, perché la metà inferiore è
    // quella del firmware, il kernel con i permessi dei suoi segmenti e la mappa diretta. Il processore
    // conosce il permesso di esecuzione, come verifica `is_supported`. Il kernel usa un proprio stack e non
    // ritorna.
    unsafe {
        asm!(
            "cli",
            "cld",
            // Registro EFER: attiva il divieto di esecuzione, che altrimenti sarebbe un bit riservato.
            "mov ecx, 0xc0000080",
            "rdmsr",
            "or eax, 1 << 11",
            "wrmsr",
            "mov cr3, rsi",
            "jmp r8",
            // Registri che le istruzioni precedenti non modificano.
            in("rsi") root,
            in("r8") entry,
            in("rdi") address,
            options(noreturn),
        )
    }
}

fn descriptor(source: &boot::MemoryDescriptor) -> Descriptor {
    Descriptor {
        kind: source.ty.0,
        start: source.phys_start,
        pages: source.page_count,
    }
}

/// Crea le tabelle: metà inferiore del firmware, mappa diretta e kernel. Restituisce l'indirizzo della
/// principale.
fn create_tables(info: &RawBootInfo, kernel: &Program<'_>) -> Result<u64, ()> {
    let current: u64;
    // SAFETY: legge soltanto un registro del processore.
    unsafe { asm!("mov {}, cr3", out(reg) current, options(nomem, nostack, preserves_flags)) };
    let mut tables = Tables::new(Firmware, current).map_err(drop)?;

    // Le aree accessibili non cambiano più: chiedere memoria al firmware ne modifica solo il tipo.
    let map = boot::memory_map(MemoryType::LOADER_DATA).map_err(drop)?;
    let data = Access {
        write: true,
        ..Access::default()
    };
    for region in map.entries().map(descriptor) {
        let length = region.pages.checked_mul(PAGE_SIZE).ok_or(())?;
        let is_reachable = region
            .start
            .checked_add(length)
            .is_some_and(|end| end <= MAX_MEMORY);
        if memory_kind(region.kind).is_direct_mapped() && length > 0 && is_reachable {
            let address = info.direct_map_offset + region.start;
            tables
                .map(address, region.start, length, data)
                .map_err(drop)?;
        }
    }
    if let Some(screen) = screen_region(info) {
        let access = Access {
            is_device: true,
            ..data
        };
        let address = info.direct_map_offset + screen.base;
        tables
            .map(address, screen.base, screen.length, access)
            .map_err(drop)?;
    }
    for segment in kernel.segments() {
        let access = Access {
            write: segment.write,
            execute: segment.execute,
            is_device: false,
        };
        let address = info.kernel_virtual_base + segment.address;
        let physical = info.kernel_physical_base + segment.address;
        tables
            .map(address, physical, segment.size, access)
            .map_err(drop)?;
    }
    Ok(tables.root())
}

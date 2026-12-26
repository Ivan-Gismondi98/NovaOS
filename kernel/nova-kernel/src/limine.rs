//! Traduzione dal protocollo di Limine a quello di NOVA.
//!
//! È l'unico modulo che conosce il loader: per cambiarlo si sostituisce questo file. Le strutture
//! seguono la specifica del protocollo Limine, revisione di base 6
//! (<https://github.com/Limine-Bootloader/limine-protocol>).
//!
//! Il kernel non può verificare i puntatori: si fida del loader, che ha già il pieno controllo
//! della macchina. I valori copiati, invece, passano tutti da [`RawBootInfo::validate`]. Per questo
//! qui non si segnalano errori: ciò che manca resta a zero e ciò che eccede mantiene il conteggio
//! originale, così è la validazione a rifiutarlo.

use core::ffi::{CStr, c_char};
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

use nova_boot_protocol::{RawBootInfo, RawRegion, RegionKind};

const BASE_REVISION: u64 = 6;

/// Il loader non supporta la revisione del protocollo richiesta dal kernel.
#[derive(Debug)]
pub(crate) struct UnsupportedRevision;

/// Richiesta che il loader completa prima di avviare il kernel, scrivendo `response`.
#[repr(C)]
struct Request<T> {
    id: [u64; 4],
    revision: u64,
    response: AtomicPtr<T>,
}

impl<T> Request<T> {
    const fn new(id: [u64; 2]) -> Self {
        Self {
            id: [0xc7b1_dd30_df4c_8b88, 0x0a82_e883_a194_f07b, id[0], id[1]],
            revision: 0,
            response: AtomicPtr::new(ptr::null_mut()),
        }
    }

    fn response(&self) -> Option<&'static T> {
        // SAFETY: il puntatore è nullo oppure indica una risposta valida del loader. La memoria
        // che la contiene non viene modificata finché il kernel non recupera quella del loader.
        unsafe { self.response.load(Ordering::Relaxed).as_ref() }
    }
}

#[repr(C)]
struct DirectMap {
    revision: u64,
    offset: u64,
}

#[repr(C)]
struct MemoryMap {
    revision: u64,
    count: u64,
    entries: *const *const MemoryMapEntry,
}

#[repr(C)]
struct MemoryMapEntry {
    base: u64,
    length: u64,
    kind: u64,
}

#[repr(C)]
struct KernelAddress {
    revision: u64,
    physical_base: u64,
    virtual_base: u64,
}

#[repr(C)]
struct CommandLine {
    revision: u64,
    text: *const c_char,
}

// `#[used]` impedisce al compilatore di eliminare le richieste e di considerare costante il loro
// contenuto, che cambia fuori dalla sua vista.

#[used]
#[unsafe(link_section = ".limine_requests.start")]
static START_MARKER: [u64; 4] = [
    0xf6b8_f4b3_9de7_d1ae,
    0xfab9_1a69_40fc_b9cf,
    0x785c_6ed0_15d3_e316,
    0x181e_920a_7852_b9d9,
];

#[used]
#[unsafe(link_section = ".limine_requests")]
static REVISION: [AtomicU64; 3] = [
    AtomicU64::new(0xf956_2b2d_5c95_a6c8),
    AtomicU64::new(0x6a7b_3849_4453_6bdc),
    AtomicU64::new(BASE_REVISION),
];

#[used]
#[unsafe(link_section = ".limine_requests")]
static DIRECT_MAP: Request<DirectMap> =
    Request::new([0x48dc_f1cb_8ad2_b852, 0x6398_4e95_9a98_244b]);

#[used]
#[unsafe(link_section = ".limine_requests")]
static MEMORY_MAP: Request<MemoryMap> =
    Request::new([0x67cf_3d9d_378a_806f, 0xe304_acdf_c50c_3c62]);

#[used]
#[unsafe(link_section = ".limine_requests")]
static KERNEL_ADDRESS: Request<KernelAddress> =
    Request::new([0x71ba_7686_3cc5_5f63, 0xb264_4a48_c516_a487]);

#[used]
#[unsafe(link_section = ".limine_requests")]
static COMMAND_LINE: Request<CommandLine> =
    Request::new([0x4b16_1536_e598_651e, 0xb390_ad4a_2f1f_303a]);

#[used]
#[unsafe(link_section = ".limine_requests.end")]
static END_MARKER: [u64; 2] = [0xadc0_e053_1bb1_0d03, 0x9572_709f_3176_4c62];

/// Copia i dati del loader nella struttura di NOVA, ancora da validare.
pub(crate) fn boot_info() -> Result<RawBootInfo, UnsupportedRevision> {
    // Il loader azzera il terzo valore se supporta la revisione richiesta.
    if REVISION[2].load(Ordering::Relaxed) != 0 {
        return Err(UnsupportedRevision);
    }

    let mut info = RawBootInfo::empty();
    if let Some(map) = DIRECT_MAP.response() {
        info.direct_map_offset = map.offset;
    }
    if let Some(kernel) = KERNEL_ADDRESS.response() {
        info.kernel_physical_base = kernel.physical_base;
        info.kernel_virtual_base = kernel.virtual_base;
        info.kernel_size = kernel_size();
    }
    if let Some(map) = MEMORY_MAP.response() {
        copy_memory_map(map, &mut info);
    }
    if let Some(line) = COMMAND_LINE.response() {
        // SAFETY: il protocollo garantisce un testo terminato da zero.
        let text = unsafe { CStr::from_ptr(line.text) }.to_bytes();
        info.command_line_length = saturate(text.len());
        for (target, byte) in info.command_line.iter_mut().zip(text) {
            *target = *byte;
        }
    }
    Ok(info)
}

fn copy_memory_map(map: &MemoryMap, info: &mut RawBootInfo) {
    let count = usize::try_from(map.count).unwrap_or(usize::MAX);
    info.region_count = saturate(count);
    for (index, region) in info.regions.iter_mut().enumerate().take(count) {
        // SAFETY: il protocollo garantisce `count` puntatori validi ad altrettante voci, e
        // `take` limita l'indice a quel numero.
        let entry = unsafe { &**map.entries.add(index) };
        *region = RawRegion {
            base: entry.base,
            length: entry.length,
            kind: region_kind(entry.kind),
            reserved: 0,
        };
    }
}

/// I tipi sconosciuti diventano zero, che la validazione rifiuta.
fn region_kind(limine: u64) -> u32 {
    let kind = match limine {
        0 => RegionKind::Usable,
        1 => RegionKind::Reserved,
        2 => RegionKind::AcpiReclaimable,
        3 => RegionKind::AcpiNvs,
        4 => RegionKind::Bad,
        5 => RegionKind::LoaderReclaimable,
        6 => RegionKind::KernelAndModules,
        7 => RegionKind::Framebuffer,
        8 => RegionKind::Firmware,
        _ => return 0,
    };
    kind as u32
}

fn saturate(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn kernel_size() -> u64 {
    unsafe extern "C" {
        // Simboli definiti in x86_64.ld: conta solo il loro indirizzo.
        static __kernel_start: u8;
        static __kernel_end: u8;
    }
    let start = (&raw const __kernel_start).addr();
    let end = (&raw const __kernel_end).addr();
    (end - start) as u64
}

//! Traduzione dal protocollo di Limine a quello di NOVA.
//!
//! Il caricatore di NOVA OS, ancora in prova, consegna già la struttura pronta: qui si traduce Limine. Le
//! strutture seguono la specifica del protocollo Limine, revisione di base 6
//! (<https://github.com/Limine-Bootloader/limine-protocol>).
//!
//! Il kernel non può verificare i puntatori: si fida del loader, che ha già il pieno controllo
//! della macchina. I valori copiati, invece, passano tutti da [`RawBootInfo::validate`]. Per questo
//! qui non si segnalano errori: ciò che manca resta a zero e ciò che eccede mantiene il conteggio
//! originale, così è la validazione a rifiutarlo.

mod firmware;

use core::ffi::{CStr, c_char};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

use crate::entry;
use nova_boot_protocol::{
    RawBootInfo, RawColorMask, RawFramebuffer, RawModule, RawRegion, RegionKind, secure_boot,
};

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

#[repr(C)]
struct Framebuffers {
    revision: u64,
    count: u64,
    entries: *const *const Framebuffer,
}

/// Solo i campi usati: la struttura del loader continua oltre.
#[repr(C)]
struct Framebuffer {
    address: *const u8,
    width: u64,
    height: u64,
    pitch: u64,
    bits_per_pixel: u16,
    memory_model: u8,
    red: RawColorMask,
    green: RawColorMask,
    blue: RawColorMask,
}

#[repr(C)]
struct RootTable {
    revision: u64,
    address: *const u8,
}

#[repr(C)]
struct FirmwareType {
    revision: u64,
    kind: u64,
}

#[repr(C)]
struct SystemTable {
    revision: u64,
    address: *const u8,
}

#[repr(C)]
struct BootDate {
    revision: u64,
    seconds: i64,
}

#[repr(C)]
struct Modules {
    revision: u64,
    count: u64,
    entries: *const *const File,
}

#[repr(C)]
struct ExecutableFile {
    revision: u64,
    file: *const File,
}

/// Solo i campi usati: la struttura del loader continua oltre.
#[repr(C)]
struct File {
    revision: u64,
    address: *const u8,
    size: u64,
    path: *const c_char,
    text: *const c_char,
    /// Tipo di supporto, indirizzi di rete e numeri che il kernel non usa.
    origin: [u32; 6],
    disk_id: [u8; 16],
    partition_id: [u8; 16],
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
#[unsafe(link_section = ".limine_requests")]
static FRAMEBUFFERS: Request<Framebuffers> =
    Request::new([0x9d58_27dc_d881_dd75, 0xa314_8604_f6fa_b11b]);

#[used]
#[unsafe(link_section = ".limine_requests")]
static ROOT_TABLE: Request<RootTable> =
    Request::new([0xc5e7_7b6b_397e_7b43, 0x2763_7845_accd_cf3c]);

#[used]
#[unsafe(link_section = ".limine_requests")]
static MODULES: Request<Modules> = Request::new([0x3e7e_2797_02be_32af, 0xca1c_4f3b_d128_0cee]);

#[used]
#[unsafe(link_section = ".limine_requests")]
static EXECUTABLE_FILE: Request<ExecutableFile> =
    Request::new([0xad97_e90e_83f1_ed67, 0x31eb_5d1c_5ff2_3b69]);

#[used]
#[unsafe(link_section = ".limine_requests")]
static BOOT_DATE: Request<BootDate> = Request::new([0x5027_46e1_84c0_88aa, 0xfbc5_ec83_e632_7893]);

#[used]
#[unsafe(link_section = ".limine_requests")]
static FIRMWARE_TYPE: Request<FirmwareType> =
    Request::new([0x8c2f_75d9_0bef_28a8, 0x7045_a468_8eac_00c3]);

#[used]
#[unsafe(link_section = ".limine_requests")]
static SYSTEM_TABLE: Request<SystemTable> =
    Request::new([0x5ceb_a516_3eaa_f6d6, 0x0a69_8161_0cf6_5fcc]);

#[used]
#[unsafe(link_section = ".limine_requests.end")]
static END_MARKER: [u64; 2] = [0xadc0_e053_1bb1_0d03, 0x9572_709f_3176_4c62];

/// Copia i dati del loader nella struttura di NOVA, ancora da validare.
///
/// # Panics
///
/// Se viene chiamata più di una volta: in seguito il kernel riusa la memoria del loader.
pub(crate) fn boot_info() -> Result<RawBootInfo, UnsupportedRevision> {
    static READ: AtomicBool = AtomicBool::new(false);
    assert!(
        !READ.swap(true, Ordering::Relaxed),
        "dati del loader già letti"
    );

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
        info.kernel_size = entry::image_size();
    }
    if let Some(map) = MEMORY_MAP.response() {
        copy_memory_map(map, &mut info);
    }
    if let Some(line) = COMMAND_LINE.response() {
        // SAFETY: il protocollo garantisce un testo terminato da zero.
        let text = unsafe { CStr::from_ptr(line.text) }.to_bytes();
        info.command_line_length = saturate(text.len());
        copy_text(&mut info.command_line, text);
    }
    if let Some(table) = ROOT_TABLE.response() {
        info.rsdp_physical = physical(table.address, &info);
    }
    if let Some(list) = FRAMEBUFFERS.response()
        && list.count > 0
    {
        // SAFETY: il protocollo garantisce `count` puntatori validi, quindi almeno il primo.
        let framebuffer = unsafe { &**list.entries };
        info.framebuffer = raw_framebuffer(framebuffer, &info);
    }
    if let Some(date) = BOOT_DATE.response() {
        info.date = date.seconds;
    }
    let is_active = match FIRMWARE_TYPE.response() {
        // Prima dell'UEFI Secure Boot non esisteva.
        Some(FirmwareType { kind: 0, .. }) => Some(false),
        _ => SYSTEM_TABLE
            .response()
            .and_then(|table| firmware::secure_boot(physical(table.address, &info), &info)),
    };
    info.secure_boot = secure_boot::number(is_active);
    if let Some(executable) = EXECUTABLE_FILE.response() {
        // SAFETY: il protocollo garantisce un puntatore valido alla descrizione del file.
        info.boot_partition = unsafe { &*executable.file }.partition_id;
    }
    if let Some(list) = MODULES.response() {
        copy_modules(list, &mut info);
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

fn raw_framebuffer(source: &Framebuffer, info: &RawBootInfo) -> RawFramebuffer {
    /// Unico modello di memoria definito dal protocollo: componenti rosso, verde e blu.
    const RGB: u8 = 1;
    RawFramebuffer {
        physical_base: physical(source.address, info),
        width: saturate(source.width),
        height: saturate(source.height),
        pitch: saturate(source.pitch),
        // Una profondità nulla fa rifiutare i modelli sconosciuti.
        bits_per_pixel: if source.memory_model == RGB {
            source.bits_per_pixel
        } else {
            0
        },
        red: source.red,
        green: source.green,
        blue: source.blue,
    }
}

fn copy_modules(list: &Modules, info: &mut RawBootInfo) {
    let count = usize::try_from(list.count).unwrap_or(usize::MAX);
    info.module_count = saturate(count);
    for index in 0..count.min(info.modules.len()) {
        // SAFETY: il protocollo garantisce `count` puntatori validi ad altrettanti file.
        let file = unsafe { &**list.entries.add(index) };
        // SAFETY: il protocollo garantisce un testo terminato da zero.
        let name = unsafe { CStr::from_ptr(file.text) }.to_bytes();
        let mut module = RawModule {
            physical_base: physical(file.address, info),
            length: file.size,
            ..RawModule::default()
        };
        // Un nome troppo lungo viene troncato: serve solo a riconoscere il modulo.
        copy_text(&mut module.name, name);
        info.modules[index] = module;
    }
}

fn copy_text(target: &mut [u8], text: &[u8]) {
    for (target, byte) in target.iter_mut().zip(text) {
        *target = *byte;
    }
}

/// Il loader indica gli indirizzi nella mappa diretta, NOVA quelli fisici. Un indirizzo estraneo
/// alla mappa dà un valore fuori dai limiti, che la validazione rifiuta.
fn physical(address: *const u8, info: &RawBootInfo) -> u64 {
    (address.addr() as u64).wrapping_sub(info.direct_map_offset)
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

fn saturate(value: impl TryInto<u32>) -> u32 {
    value.try_into().unwrap_or(u32::MAX)
}

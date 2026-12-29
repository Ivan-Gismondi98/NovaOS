//! Punto di ingresso del kernel.

use core::arch::naked_asm;
use core::cell::UnsafeCell;
use core::ops::Range;

use nova_boot_protocol::RawBootInfo;
use nova_hal::Access;

const STACK_SIZE: usize = 64 * 1024;

#[repr(C, align(4096))]
struct Stack(UnsafeCell<[u8; STACK_SIZE]>);

// SAFETY: la memoria è usata solo come stack dell'unico processore attivo, mai tramite riferimenti.
unsafe impl Sync for Stack {}

// Lo script del linker colloca questa sezione dopo una pagina non mappata.
#[unsafe(link_section = ".kernel_stack")]
static STACK: Stack = Stack(UnsafeCell::new([0; STACK_SIZE]));

/// Riceve il controllo dal loader e passa allo stack del kernel: quello del loader sta in memoria
/// che in seguito verrà recuperata.
///
/// # Safety
///
/// Va chiamata una sola volta, dal loader, con lo stato della macchina definito in
/// docs/boot/protocollo-di-avvio.md: 64 bit, segmenti del kernel mappati, interrupt disabilitati e nel primo
/// argomento i dati di avvio. Limine vi lascia zero.
#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
#[unsafe(no_mangle)]
unsafe extern "C" fn _start() -> ! {
    // `call` lascia lo stack allineato come richiede la convenzione System V.
    naked_asm!(
        "lea rsp, [rip + {stack} + {size}]",
        "xor ebp, ebp",
        "call {main}",
        "ud2",
        stack = sym STACK,
        size = const STACK_SIZE,
        main = sym main,
    )
}

/// Come sopra, per ARM64.
///
/// # Safety
///
/// Come sopra.
#[cfg(target_arch = "aarch64")]
#[unsafe(naked)]
#[unsafe(no_mangle)]
unsafe extern "C" fn _start() -> ! {
    // Il loader può usare il registro dello stack riservato ai programmi.
    naked_asm!(
        "msr spsel, #1",
        "adrp x9, {stack}",
        "add x9, x9, :lo12:{stack}",
        "mov x10, #{size}",
        "add sp, x9, x10",
        "mov x29, xzr",
        "mov x30, xzr",
        "bl {main}",
        "udf #0",
        stack = sym STACK,
        size = const STACK_SIZE,
        main = sym main,
    )
}

/// `_start` non modifica il registro del primo argomento.
extern "C" fn main(info: *const RawBootInfo) -> ! {
    crate::kernel_main(info)
}

/// Indirizzo assegnato dal linker all'inizio del kernel, prima dello spostamento del loader.
const LINKED_BASE: u64 = 0xffff_ffff_8000_0000;

unsafe extern "C" {
    // Simboli definiti nello script del linker: conta solo il loro indirizzo.
    static __kernel_start: u8;
    static __entry_start: u8;
    static __entry_end: u8;
    static __rodata_start: u8;
    static __data_start: u8;
    static __data_end: u8;
    static __stack_start: u8;
    static __kernel_end: u8;
}

fn image_start() -> u64 {
    (&raw const __kernel_start).addr() as u64
}

fn image_end() -> u64 {
    (&raw const __kernel_end).addr() as u64
}

pub(crate) fn image_size() -> u64 {
    image_end() - image_start()
}

/// Parti del kernel con i rispettivi permessi: inizio, fine, accesso. Tra i dati e lo stack resta
/// una pagina non mappata.
pub(crate) fn segments() -> [(u64, u64, Access); 4] {
    let rodata = (&raw const __rodata_start).addr() as u64;
    let data = (&raw const __data_start).addr() as u64;
    let data_end = (&raw const __data_end).addr() as u64;
    let stack = (&raw const __stack_start).addr() as u64;
    [
        (image_start(), rodata, Access::READ_EXECUTE),
        (rodata, data, Access::READ),
        (data, data_end, Access::READ_WRITE),
        (stack, image_end(), Access::READ_WRITE),
    ]
}

/// Codice con cui si entra nel kernel e se ne esce, da un programma.
pub(crate) fn entry_code() -> Range<u64> {
    (&raw const __entry_start).addr() as u64..(&raw const __entry_end).addr() as u64
}

/// Posizione di un'istruzione nel file del kernel, dove si trovano i simboli di debug.
pub(crate) fn linked_address(address: u64) -> Option<u64> {
    let offset = address.checked_sub(image_start())?;
    (offset < image_size()).then_some(LINKED_BASE + offset)
}

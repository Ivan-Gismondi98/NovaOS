//! Avvio degli altri processori.
//!
//! Il firmware avvia un processore a un indirizzo fisico, senza tabelle di pagina né cache. Il codice qui sotto, copiato in
//! una pagina mappata allo stesso indirizzo, gli dà le stesse tabelle e protezioni del processore che lo avvia.

use core::arch::global_asm;
use core::mem::offset_of;
use core::ptr;

use super::{firmware, read_register};
use crate::{ControllerId, PAGE_SIZE, StartupError};

/// Dati per il codice di avvio, collocati subito dopo di esso nella stessa pagina.
#[repr(C)]
struct Parameters {
    lower_tables: u64,
    upper_tables: u64,
    translation: u64,
    memory_kinds: u64,
    vector_access: u64,
    control: u64,
    stack: u64,
    argument: u64,
    entry: u64,
    /// Valore di `HCR_EL2` per un processore che parte dal livello di eccezione 2.
    hypervisor: u64,
    /// Livello di eccezione del kernel, nella forma di `CurrentEL`.
    level: u64,
    padding: u64,
}

const LEVEL_1: u64 = 1 << 2;
const LEVEL_2: u64 = 2 << 2;

// La sezione è di sola lettura: qui il codice è un dato da copiare. I riferimenti sono relativi, quindi non dipendono
// dalla posizione del kernel.
global_asm!(
    ".pushsection .rodata.nova_startup, \"a\"",
    ".balign 16",
    ".globl nova_startup_begin",
    "nova_startup_begin:",
    "msr daifset, #0xf",
    "adr x0, nova_startup_parameters",
    "ldp x1, x2, [x0, #{hypervisor}]",
    "mrs x3, CurrentEL",
    "cmp x3, #{level_1}",
    "b.eq 4f",
    // Il firmware avvia i processori al livello più alto disponibile, anche quando il kernel usa l'1. Il timer, il
    // controller degli interrupt e gli altri registri non devono dipendere dal livello 2.
    "mov x4, #3",
    "msr cnthctl_el2, x4",
    "msr cntvoff_el2, xzr",
    "msr hstr_el2, xzr",
    "mov x4, #0xf",
    "msr s3_4_c12_c9_5, x4",
    "isb",
    "cmp x2, #{level_1}",
    "b.eq 3f",
    "msr hcr_el2, x1",
    "isb",
    "b 4f",
    "3:",
    // Bit sempre accesi, senza alcun divieto.
    "mov x4, #0x33ff",
    "msr cptr_el2, x4",
    "mrs x4, midr_el1",
    "msr vpidr_el2, x4",
    "mrs x4, mpidr_el1",
    "msr vmpidr_el2, x4",
    "msr hcr_el2, x1",
    // Senza tabelle di pagina, fino al valore definitivo.
    "movz x4, #0x0800",
    "movk x4, #0x30d0, lsl #16",
    "msr sctlr_el1, x4",
    "mov x4, #0x3c5",
    "msr spsr_el2, x4",
    "adr x4, 4f",
    "msr elr_el2, x4",
    "isb",
    "eret",
    "4:",
    "msr spsel, #1",
    "ldp x1, x2, [x0, #{tables}]",
    "ldp x3, x4, [x0, #{translation}]",
    "ldp x5, x6, [x0, #{vector_access}]",
    "ldp x7, x8, [x0, #{stack}]",
    "ldr x9, [x0, #{entry}]",
    "msr ttbr0_el1, x1",
    "msr ttbr1_el1, x2",
    "msr tcr_el1, x3",
    "msr mair_el1, x4",
    "msr cpacr_el1, x5",
    "isb",
    "tlbi vmalle1",
    "dsb nsh",
    "ic iallu",
    "dsb nsh",
    "isb",
    "msr sctlr_el1, x6",
    "isb",
    "mov sp, x7",
    "mov x0, x8",
    "mov x29, xzr",
    "mov x30, xzr",
    "br x9",
    ".balign 8",
    ".globl nova_startup_parameters",
    "nova_startup_parameters:",
    ".skip {size}",
    ".globl nova_startup_end",
    "nova_startup_end:",
    ".popsection",
    tables = const offset_of!(Parameters, lower_tables),
    translation = const offset_of!(Parameters, translation),
    vector_access = const offset_of!(Parameters, vector_access),
    stack = const offset_of!(Parameters, stack),
    entry = const offset_of!(Parameters, entry),
    hypervisor = const offset_of!(Parameters, hypervisor),
    level_1 = const LEVEL_1,
    size = const size_of::<Parameters>(),
);

unsafe extern "C" {
    static nova_startup_begin: u8;
    static nova_startup_parameters: u8;
    static nova_startup_end: u8;
}

/// La pagina per [`write_startup_page`] può stare ovunque.
pub const STARTS_IN_LOW_MEMORY: bool = false;

/// Scrive in una pagina il codice di avvio per un processore.
///
/// `physical` è l'indirizzo della pagina, `writable` lo stesso visto dal kernel in scrittura.
/// Il nuovo processore chiama `entry` con `argument`, sullo stack che termina a `stack_top`.
///
/// # Safety
///
/// La pagina deve essere RAM riservata a questo uso, e mappata in esecuzione allo stesso indirizzo virtuale finché il
/// processore non raggiunge `entry`. Lo stack deve essere riservato al nuovo processore e allineato a 16 byte.
pub unsafe fn write_startup_page(
    physical: u64,
    writable: *mut u8,
    stack_top: u64,
    argument: usize,
    entry: extern "C" fn(usize) -> !,
) -> Result<(), StartupError> {
    if !physical.is_multiple_of(PAGE_SIZE) {
        return Err(StartupError::Page);
    }
    let level = read_register!("CurrentEL");
    let hypervisor = if level == LEVEL_2 {
        read_register!("hcr_el2")
    } else {
        /// Il livello 1 usa 64 bit.
        const WIDE: u64 = 1 << 31;
        WIDE
    };
    let values = Parameters {
        lower_tables: read_register!("ttbr0_el1"),
        upper_tables: read_register!("ttbr1_el1"),
        translation: read_register!("tcr_el1"),
        memory_kinds: read_register!("mair_el1"),
        vector_access: read_register!("cpacr_el1"),
        control: read_register!("sctlr_el1"),
        stack: stack_top,
        argument: argument as u64,
        entry: entry as usize as u64,
        hypervisor,
        level,
        padding: 0,
    };
    let begin = &raw const nova_startup_begin;
    let offset = |symbol: *const u8| symbol.addr() - begin.addr();
    let length = offset(&raw const nova_startup_end);
    assert!(length <= PAGE_SIZE as usize, "codice di avvio troppo lungo");
    // SAFETY: il codice sta nell'immagine del kernel; la destinazione è una pagina riservata a questo uso, che lo contiene
    // per intero.
    unsafe {
        ptr::copy_nonoverlapping(begin, writable, length);
        writable
            .add(offset(&raw const nova_startup_parameters))
            .cast::<Parameters>()
            .write_unaligned(values);
    }
    // Il nuovo processore legge direttamente dalla memoria.
    super::write_back(writable, length);
    Ok(())
}

/// Controlla che un processore sia spento, cioè pronto per [`start_processor`]. L'interfaccia del firmware non permette di
/// spegnerlo da qui.
///
/// # Panics
///
/// Se il processore è acceso ma non ha risposto al kernel: potrebbe eseguire in ritardo la pagina di avvio, quando
/// contiene già i dati di un altro.
///
/// # Safety
///
/// Nessuna condizione su ARM64.
pub unsafe fn reset_processor(controller: ControllerId) {
    assert!(
        firmware::is_off(controller),
        "processore {:#x} acceso senza rispondere al kernel",
        controller.get()
    );
}

/// Avvia un processore dal codice scritto con [`write_startup_page`]. Se è già partito non ha effetto.
///
/// # Safety
///
/// `physical` deve essere l'indirizzo di una pagina già scritta.
pub unsafe fn start_processor(controller: ControllerId, physical: u64) {
    // SAFETY: garantito da chi chiama.
    unsafe { firmware::start(controller, physical) };
}

//! Avvio degli altri processori.
//!
//! Un processore appena avviato è in modalità a 16 bit ed esegue la pagina indicata dal messaggio
//! di avvio, sotto il primo MiB. Il codice qui sotto, copiato in quella pagina, lo porta a 64 bit
//! con le stesse tabelle di pagina e le stesse protezioni del processore che lo avvia.

use core::arch::{asm, global_asm};
use core::mem::offset_of;
use core::ptr;

use super::{interrupts, registers};
use crate::{ControllerId, PAGE_SIZE, StartupError};

/// [`write_startup_page`] accetta solo una pagina sotto il primo MiB.
pub const STARTS_IN_LOW_MEMORY: bool = true;

const FEATURES: u32 = 0xc000_0080;
/// Indica che i 64 bit sono attivi: lo imposta il processore, non si può scrivere.
const LONG_MODE_ACTIVE: u64 = 1 << 10;

/// Dati per il codice di avvio, collocati subito dopo di esso nella stessa pagina.
#[repr(C)]
struct Parameters {
    root: u32,
    control_4: u32,
    control_0: u32,
    features: u32,
    /// Indirizzo e segmento del codice a 64 bit.
    long_offset: u32,
    long_segment: u16,
    /// Tabella dei segmenti provvisoria: limite e indirizzo.
    segments_limit: u16,
    segments_base: u32,
    padding: u32,
    segments: [u64; 3],
    stack: u64,
    argument: u64,
    entry: u64,
}

const SIZE: usize = size_of::<Parameters>();

// La sezione è di sola lettura: qui il codice è un dato da copiare. I riferimenti sono differenze
// tra etichette, quindi non dipendono dalla posizione del kernel.
global_asm!(
    ".pushsection .rodata.nova_startup, \"a\"",
    ".balign 16",
    ".globl nova_startup_begin",
    "nova_startup_begin:",
    ".code16",
    "cli",
    "cld",
    "movw %cs, %ax",
    "movw %ax, %ds",
    "movl (nova_startup_parameters - nova_startup_begin + {control_4}), %eax",
    "movl %eax, %cr4",
    "movl (nova_startup_parameters - nova_startup_begin + {root}), %eax",
    "movl %eax, %cr3",
    "movl ${features_register}, %ecx",
    "movl (nova_startup_parameters - nova_startup_begin + {features}), %eax",
    "xorl %edx, %edx",
    "wrmsr",
    "lgdtl (nova_startup_parameters - nova_startup_begin + {segments_limit})",
    // Attiva insieme modalità protetta, paginazione e 64 bit.
    "movl (nova_startup_parameters - nova_startup_begin + {control_0}), %eax",
    "movl %eax, %cr0",
    "ljmpl *(nova_startup_parameters - nova_startup_begin + {long_offset})",
    // Secondo punto di ingresso, a 32 bit e senza paginazione: vedere `protected_entry`.
    ".code32",
    ".globl nova_startup_protected",
    "nova_startup_protected:",
    "cli",
    "cld",
    // L'operando dell'istruzione è l'indirizzo della pagina, scritto da `write_startup_page`.
    ".byte 0xbb",
    ".globl nova_startup_page",
    "nova_startup_page:",
    ".long 0",
    "movl (nova_startup_parameters - nova_startup_begin + {control_4})(%ebx), %eax",
    "movl %eax, %cr4",
    "movl (nova_startup_parameters - nova_startup_begin + {root})(%ebx), %eax",
    "movl %eax, %cr3",
    "movl ${features_register}, %ecx",
    "movl (nova_startup_parameters - nova_startup_begin + {features})(%ebx), %eax",
    "xorl %edx, %edx",
    "wrmsr",
    "lgdtl (nova_startup_parameters - nova_startup_begin + {segments_limit})(%ebx)",
    "movl (nova_startup_parameters - nova_startup_begin + {control_0})(%ebx), %eax",
    "movl %eax, %cr0",
    "ljmpl *(nova_startup_parameters - nova_startup_begin + {long_offset})(%ebx)",
    ".code64",
    ".globl nova_startup_long",
    "nova_startup_long:",
    "movw $0x10, %ax",
    "movw %ax, %ds",
    "movw %ax, %es",
    "movw %ax, %ss",
    "movq (nova_startup_parameters + {stack})(%rip), %rsp",
    "movq (nova_startup_parameters + {argument})(%rip), %rdi",
    "xorl %ebp, %ebp",
    "callq *(nova_startup_parameters + {entry})(%rip)",
    "ud2",
    ".balign 8",
    ".globl nova_startup_parameters",
    "nova_startup_parameters:",
    ".skip {size}",
    ".globl nova_startup_end",
    "nova_startup_end:",
    ".popsection",
    features_register = const FEATURES,
    root = const offset_of!(Parameters, root),
    control_4 = const offset_of!(Parameters, control_4),
    control_0 = const offset_of!(Parameters, control_0),
    features = const offset_of!(Parameters, features),
    segments_limit = const offset_of!(Parameters, segments_limit),
    long_offset = const offset_of!(Parameters, long_offset),
    stack = const offset_of!(Parameters, stack),
    argument = const offset_of!(Parameters, argument),
    entry = const offset_of!(Parameters, entry),
    size = const SIZE,
    options(att_syntax)
);

unsafe extern "C" {
    static nova_startup_begin: u8;
    static nova_startup_protected: u8;
    static nova_startup_page: u8;
    static nova_startup_long: u8;
    static nova_startup_parameters: u8;
    static nova_startup_end: u8;
}

/// Scrive in una pagina il codice di avvio per un processore.
///
/// `physical` è l'indirizzo della pagina, `writable` lo stesso visto dal kernel in scrittura.
/// Il nuovo processore chiama `entry` con `argument`, sullo stack che termina a `stack_top`.
///
/// # Safety
///
/// La pagina deve essere RAM sotto il primo MiB, riservata a questo uso, e mappata in esecuzione
/// allo stesso indirizzo virtuale finché il processore non raggiunge `entry`. Lo stack deve
/// essere riservato al nuovo processore e allineato a 16 byte.
pub unsafe fn write_startup_page(
    physical: u64,
    writable: *mut u8,
    stack_top: u64,
    argument: usize,
    entry: extern "C" fn(usize) -> !,
) -> Result<(), StartupError> {
    let page = u32::try_from(physical)
        .ok()
        .filter(|page| *page < 1024 * 1024 && u64::from(*page).is_multiple_of(PAGE_SIZE))
        .ok_or(StartupError::Page)?;

    let (control_0, root, control_4): (u64, u64, u64);
    // SAFETY: legge soltanto registri di controllo.
    unsafe {
        asm!(
            "mov {}, cr0", "mov {}, cr3", "mov {}, cr4",
            out(reg) control_0, out(reg) root, out(reg) control_4,
            options(nomem, nostack, preserves_flags)
        );
    }
    // SAFETY: il registro esiste su ogni processore a 64 bit.
    let features = unsafe { registers::read(FEATURES) } & !LONG_MODE_ACTIVE;
    // Il codice a 16 bit carica solo 32 bit di indirizzo.
    let root = u32::try_from(root).map_err(|_| StartupError::PageTables)?;

    let begin = &raw const nova_startup_begin;
    let offset = |symbol: *const u8| symbol.addr() - begin.addr();
    let parameters = offset(&raw const nova_startup_parameters);
    let values = Parameters {
        root,
        control_4: control_4 as u32,
        control_0: control_0 as u32,
        features: features as u32,
        long_offset: page + offset(&raw const nova_startup_long) as u32,
        long_segment: 0x08,
        segments_limit: 3 * 8 - 1,
        segments_base: page + (parameters + offset_of!(Parameters, segments)) as u32,
        padding: 0,
        // Codice e dati, già segnati come usati: altrimenti il processore proverebbe a scriverlo
        // qui, in una pagina di sola lettura.
        segments: [0, 0x00af_9b00_0000_ffff, 0x00cf_9300_0000_ffff],
        stack: stack_top,
        argument: argument as u64,
        entry: entry as usize as u64,
    };
    let length = offset(&raw const nova_startup_end);
    assert!(length <= PAGE_SIZE as usize, "codice di avvio troppo lungo");
    // SAFETY: il codice sta nell'immagine del kernel; la destinazione è una pagina riservata a
    // questo uso, che lo contiene per intero.
    unsafe {
        ptr::copy_nonoverlapping(begin, writable, length);
        writable
            .add(parameters)
            .cast::<Parameters>()
            .write_unaligned(values);
        writable
            .add(offset(&raw const nova_startup_page))
            .cast::<u32>()
            .write_unaligned(page);
    }
    Ok(())
}

/// Punto di ingresso, nella pagina `page` scritta con [`write_startup_page`], per un processore già a 32 bit, senza
/// paginazione e con segmenti che comprendono tutta la memoria. L'inizio della pagina serve a quelli a 16 bit.
#[must_use]
pub fn protected_entry(page: u64) -> u64 {
    page + ((&raw const nova_startup_protected).addr() - (&raw const nova_startup_begin).addr())
        as u64
}

/// Riporta un processore allo stato iniziale, in cui attende il messaggio di avvio.
///
/// # Safety
///
/// Il processore non deve eseguire codice del kernel: perderebbe il proprio stato.
pub unsafe fn reset_processor(controller: ControllerId) {
    const INIT: u32 = 0b101 << 8;
    interrupts::send(controller, INIT);
}

/// Avvia un processore dal codice scritto con [`write_startup_page`]. Prima va riportato allo
/// stato iniziale con [`reset_processor`]; se è già partito il messaggio non ha effetto.
///
/// # Safety
///
/// `physical` deve essere l'indirizzo di una pagina già scritta.
pub unsafe fn start_processor(controller: ControllerId, physical: u64) {
    const STARTUP: u32 = 0b110 << 8;
    interrupts::send(controller, STARTUP | (physical / PAGE_SIZE) as u32 & 0xff);
}

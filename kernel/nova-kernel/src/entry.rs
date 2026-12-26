//! Punto di ingresso del kernel.

use core::arch::naked_asm;
use core::cell::UnsafeCell;

const STACK_SIZE: usize = 64 * 1024;

#[repr(C, align(4096))]
struct Stack(UnsafeCell<[u8; STACK_SIZE]>);

// SAFETY: la memoria è usata solo come stack dell'unico processore attivo, mai tramite riferimenti.
unsafe impl Sync for Stack {}

// x86_64.ld colloca questa sezione dopo una pagina non mappata.
#[unsafe(link_section = ".kernel_stack")]
static STACK: Stack = Stack(UnsafeCell::new([0; STACK_SIZE]));

/// Riceve il controllo dal loader e passa allo stack del kernel: quello del loader sta in memoria
/// che in seguito verrà recuperata.
///
/// # Safety
///
/// Va chiamata una sola volta, dal loader, con lo stato della macchina definito dal protocollo
/// Limine: 64 bit, segmenti del kernel mappati, interrupt disabilitati.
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

extern "C" fn main() -> ! {
    crate::kernel_main()
}

/// Indirizzo assegnato dal linker all'inizio del kernel, prima dello spostamento del loader.
const LINKED_BASE: u64 = 0xffff_ffff_8000_0000;

unsafe extern "C" {
    // Simboli definiti in x86_64.ld: conta solo il loro indirizzo.
    static __kernel_start: u8;
    static __kernel_end: u8;
}

fn image_start() -> u64 {
    (&raw const __kernel_start).addr() as u64
}

pub(crate) fn image_size() -> u64 {
    (&raw const __kernel_end).addr() as u64 - image_start()
}

/// Posizione di un'istruzione nel file del kernel, dove si trovano i simboli di debug.
pub(crate) fn linked_address(address: u64) -> Option<u64> {
    let offset = address.checked_sub(image_start())?;
    (offset < image_size()).then_some(LINKED_BASE + offset)
}

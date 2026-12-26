//! Punto di ingresso del kernel.

use core::arch::naked_asm;
use core::cell::UnsafeCell;

const STACK_SIZE: usize = 64 * 1024;

#[repr(C, align(4096))]
struct Stack(UnsafeCell<[u8; STACK_SIZE]>);

// SAFETY: la memoria è usata solo come stack dell'unico processore attivo, mai tramite riferimenti.
unsafe impl Sync for Stack {}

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

//! Istruzioni di ARM64.

use core::arch::{asm, naked_asm};

/// Vedere [`crate::call`]. Restituisce il risultato non ancora interpretato.
///
/// # Safety
///
/// Come per [`crate::call`].
pub(crate) unsafe fn call(number: u64, arguments: [u64; 3]) -> u64 {
    let result: u64;
    // SAFETY: il kernel conserva tutti i registri tranne x0 e usa soltanto la memoria indicata.
    // Per il resto garantisce chi chiama.
    unsafe {
        asm!(
            "svc #{vector}",
            vector = const nova_abi::VECTOR,
            in("x8") number,
            inlateout("x0") arguments[0] => result,
            in("x1") arguments[1],
            in("x2") arguments[2],
            options(nostack, preserves_flags)
        );
    }
    result
}

/// Copia memoria che altri possono modificare nello stesso momento.
///
/// # Safety
///
/// `source` deve essere leggibile e `target` scrivibile per `length` byte, senza sovrapporsi.
pub(crate) unsafe fn copy(source: *const u8, target: *mut u8, length: usize) {
    // SAFETY: garantito da chi chiama. Per il compilatore è un'operazione unica e opaca, quindi una modifica
    // contemporanea non rende indefinito il comportamento del programma.
    unsafe {
        asm!(
            "cbz {blocks}, 3f",
            "2:",
            "ldp {first}, {second}, [{source}], #16",
            "stp {first}, {second}, [{target}], #16",
            "subs {blocks}, {blocks}, #1",
            "b.ne 2b",
            "3:",
            "cbz {rest}, 5f",
            "4:",
            "ldrb {first:w}, [{source}], #1",
            "strb {first:w}, [{target}], #1",
            "subs {rest}, {rest}, #1",
            "b.ne 4b",
            "5:",
            blocks = inout(reg) length / 16 => _,
            rest = inout(reg) length % 16 => _,
            source = inout(reg) source => _,
            target = inout(reg) target => _,
            first = out(reg) _,
            second = out(reg) _,
            options(nostack)
        );
    }
}

/// Inizio di un thread: chiama il primo argomento, passandogli il secondo.
#[unsafe(naked)]
pub(crate) unsafe extern "C" fn begin() -> ! {
    naked_asm!("mov x2, x0", "mov x0, x1", "blr x2", "udf #0")
}

/// Un programma non può chiedere al processore se ha un generatore di numeri casuali: li fornisce il kernel.
pub(crate) fn has_random() -> bool {
    false
}

/// Vedere [`has_random`].
pub(crate) fn random() -> Option<u64> {
    None
}

/// Definisce il punto di ingresso di un programma, che chiama la funzione indicata con i tre argomenti del kernel.
#[macro_export]
macro_rules! entry_point {
    ($start:ident) => {
        #[unsafe(no_mangle)]
        #[unsafe(naked)]
        unsafe extern "C" fn _start() -> ! {
            ::core::arch::naked_asm!("bl {start}", "udf #0", start = sym $start)
        }
    };
}

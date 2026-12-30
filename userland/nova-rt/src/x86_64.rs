//! Istruzioni di x86-64.

use core::arch::{asm, naked_asm};

/// Vedere [`crate::call`]. Restituisce il risultato non ancora interpretato.
///
/// # Safety
///
/// Come per [`crate::call`].
pub(crate) unsafe fn call(number: u64, arguments: [u64; 3]) -> u64 {
    let result: u64;
    // SAFETY: il kernel conserva tutti i registri tranne rax e usa soltanto la memoria indicata.
    // Per il resto garantisce chi chiama.
    unsafe {
        asm!(
            "int {vector}",
            vector = const nova_abi::VECTOR,
            inlateout("rax") number => result,
            in("rdi") arguments[0],
            in("rsi") arguments[1],
            in("rdx") arguments[2],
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
            "rep movsq",
            "mov ecx, {rest:e}",
            "rep movsb",
            rest = in(reg) length % 8,
            inout("rcx") length / 8 => _,
            inout("rsi") source => _,
            inout("rdi") target => _,
            options(nostack, preserves_flags)
        );
    }
}

/// Inizio di un thread: chiama il primo argomento, passandogli il secondo. Il kernel allinea lo stack a 16 byte, ma una
/// funzione se lo aspetta dopo una `call`.
#[unsafe(naked)]
pub(crate) unsafe extern "C" fn begin() -> ! {
    naked_asm!("mov rax, rdi", "mov rdi, rsi", "call rax", "ud2")
}

/// Vero se il processore ha un proprio generatore di numeri casuali.
pub(crate) fn has_random() -> bool {
    const GENERATOR: u32 = 1 << 30;
    core::arch::x86_64::__cpuid(1).ecx & GENERATOR != 0
}

/// Numero casuale del processore, se ne ha uno pronto. Solo se [`has_random`].
pub(crate) fn random() -> Option<u64> {
    let value: u64;
    let ready: u8;
    // SAFETY: chi chiama ha controllato che l'istruzione esista. Non usa memoria.
    unsafe {
        asm!("rdrand {}", "setc {}", out(reg) value, out(reg_byte) ready, options(nomem, nostack));
    }
    (ready != 0).then_some(value)
}

/// Definisce il punto di ingresso di un programma, che chiama la funzione indicata con i tre argomenti del kernel.
#[macro_export]
macro_rules! entry_point {
    ($start:ident) => {
        /// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
        #[unsafe(no_mangle)]
        #[unsafe(naked)]
        unsafe extern "C" fn _start() -> ! {
            ::core::arch::naked_asm!("call {start}", "ud2", start = sym $start)
        }
    };
}

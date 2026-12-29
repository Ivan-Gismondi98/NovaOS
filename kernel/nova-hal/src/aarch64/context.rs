//! Cambio di contesto tra thread del kernel.

use core::arch::naked_asm;

/// Punto in cui riprendere un thread fermo: i registri stanno sul suo stack.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Context {
    stack: u64,
}

/// Registri che una funzione deve conservare, da x19 a x30.
const SAVED: usize = 12;

impl Context {
    /// Contesto da riempire con [`switch_context`]. Non si può riprendere prima.
    pub const EMPTY: Self = Self { stack: 0 };

    /// Prepara uno stack nuovo: alla prima ripresa viene chiamata `entry` con `argument`, con gli
    /// interrupt disabilitati.
    ///
    /// # Safety
    ///
    /// `stack_top` deve essere la fine, allineata a 16 byte, di uno stack scrivibile e riservato al
    /// thread.
    #[must_use]
    pub unsafe fn new(stack_top: u64, entry: extern "C" fn(usize) -> !, argument: usize) -> Self {
        // Nell'ordine in cui `switch_context` li riprende. Lo zero in x29 ferma chi risale le chiamate.
        let mut frame = [0; SAVED];
        frame[0] = argument as u64;
        frame[1] = entry as usize as u64;
        frame[SAVED - 1] = first_entry as *const () as usize as u64;
        let stack = stack_top - size_of_val(&frame) as u64;
        // SAFETY: lo stack è riservato al thread, che non è ancora partito.
        unsafe { (stack as *mut [u64; SAVED]).write(frame) };
        Self { stack }
    }
}

#[unsafe(naked)]
unsafe extern "C" fn first_entry() {
    naked_asm!("mov x0, x19", "blr x20", "udf #0")
}

/// Salva il contesto attuale in `from` e riprende `to`. Ritorna quando qualcuno riprende `from`.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati. `to` deve essere un contesto fermo, il cui stack esista
/// ancora, e nessun altro processore può riprendere `from` prima della fine del salvataggio.
#[unsafe(naked)]
pub unsafe extern "C" fn switch_context(from: *mut Context, to: *const Context) {
    naked_asm!(
        "sub sp, sp, #{size}",
        "stp x19, x20, [sp]",
        "stp x21, x22, [sp, #16]",
        "stp x23, x24, [sp, #32]",
        "stp x25, x26, [sp, #48]",
        "stp x27, x28, [sp, #64]",
        "stp x29, x30, [sp, #80]",
        "mov x9, sp",
        "str x9, [x0]",
        "ldr x9, [x1]",
        "mov sp, x9",
        "ldp x19, x20, [sp]",
        "ldp x21, x22, [sp, #16]",
        "ldp x23, x24, [sp, #32]",
        "ldp x25, x26, [sp, #48]",
        "ldp x27, x28, [sp, #64]",
        "ldp x29, x30, [sp, #80]",
        "add sp, sp, #{size}",
        "ret",
        size = const SAVED * 8,
    )
}

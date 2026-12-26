//! Cambio di contesto tra thread del kernel.

use core::arch::naked_asm;

/// Punto in cui riprendere un thread fermo: i registri stanno sul suo stack.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Context {
    stack: u64,
}

impl Context {
    /// Contesto da riempire con [`switch_context`]. Non si può riprendere prima.
    pub const EMPTY: Self = Self { stack: 0 };

    pub(super) fn stack_pointer(&self) -> u64 {
        self.stack
    }

    /// Prepara uno stack nuovo: alla prima ripresa viene chiamata `entry` con `argument`, con gli
    /// interrupt disabilitati.
    ///
    /// # Safety
    ///
    /// `stack_top` deve essere la fine, allineata a 16 byte, di uno stack scrivibile e riservato al
    /// thread.
    #[must_use]
    pub unsafe fn new(stack_top: u64, entry: extern "C" fn(usize) -> !, argument: usize) -> Self {
        // Nell'ordine in cui `switch_context` li riprende: r15, r14, r13, r12, rbx, rbp, ritorno.
        // L'ultimo zero ferma chi risale le chiamate.
        let frame = [
            0,
            0,
            entry as usize as u64,
            argument as u64,
            0,
            0,
            first_entry as *const () as usize as u64,
            0,
        ];
        let stack = stack_top - size_of_val(&frame) as u64;
        // SAFETY: garantito da chi chiama.
        unsafe { (stack as *mut [u64; 8]).write(frame) };
        Self { stack }
    }
}

/// Salva il contesto corrente in `from` e riprende `to`. Ritorna quando qualcuno riprende `from`,
/// anche su un altro processore.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati. `to` deve essere un contesto fermo, che nessun altro
/// processore può riprendere; `from` non va ripreso prima che questa funzione lo abbia salvato.
#[unsafe(naked)]
pub unsafe extern "C" fn switch_context(from: *mut Context, to: *const Context) {
    // Gli altri registri appartengono a chi chiama, secondo la convenzione System V.
    naked_asm!(
        "push rbp",
        "push rbx",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "mov [rdi], rsp",
        "mov rsp, [rsi]",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rbx",
        "pop rbp",
        "ret",
    )
}

/// Primo codice di un thread. Qui lo stack è allineato come prima di una chiamata.
#[unsafe(naked)]
unsafe extern "C" fn first_entry() {
    naked_asm!("add rsp, 8", "mov rdi, r12", "call r13", "ud2")
}

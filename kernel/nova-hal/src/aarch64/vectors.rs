//! Registri vettoriali e in virgola mobile dei programmi. Il kernel non li usa, quindi restano intatti durante chiamate e
//! interrupt: basta salvarli quando il processore passa a un altro thread.
//!
//! I registri di SVE e SME restano vietati.

use core::arch::asm;

/// Nessuna estensione facoltativa di cui mostrare lo stato all'avvio.
pub const WIDE_VECTORS: Option<&str> = None;

/// Le istruzioni SVE sono vietate.
#[must_use]
pub fn has_wide_vectors() -> bool {
    false
}

/// I 32 registri da 128 bit di un thread, con la configurazione e gli esiti dei calcoli.
#[derive(Clone, Copy)]
#[repr(C, align(16))]
pub struct VectorState {
    registers: [u128; 32],
    /// `FPCR` e `FPSR`.
    control: [u64; 2],
}

impl VectorState {
    /// Valori con cui parte un programma: registri a zero ed errori di calcolo ignorati.
    pub const INITIAL: Self = Self {
        registers: [0; 32],
        control: [0; 2],
    };

    /// Copia i registri del processore corrente.
    pub fn save(&mut self) {
        // SAFETY: l'area ha la dimensione dei registri, che ogni processore a 64 bit usato da questo kernel possiede.
        unsafe {
            asm!(
                ".arch_extension fp",
                ".arch_extension simd",
                "stp q0, q1, [{area}]",
                "stp q2, q3, [{area}, #32]",
                "stp q4, q5, [{area}, #64]",
                "stp q6, q7, [{area}, #96]",
                "stp q8, q9, [{area}, #128]",
                "stp q10, q11, [{area}, #160]",
                "stp q12, q13, [{area}, #192]",
                "stp q14, q15, [{area}, #224]",
                "stp q16, q17, [{area}, #256]",
                "stp q18, q19, [{area}, #288]",
                "stp q20, q21, [{area}, #320]",
                "stp q22, q23, [{area}, #352]",
                "stp q24, q25, [{area}, #384]",
                "stp q26, q27, [{area}, #416]",
                "stp q28, q29, [{area}, #448]",
                "stp q30, q31, [{area}, #480]",
                "mrs {first}, fpcr",
                "mrs {second}, fpsr",
                "str {first}, [{area}, #512]",
                "str {second}, [{area}, #520]",
                ".arch_extension nosimd",
                ".arch_extension nofp",
                area = in(reg) &raw mut *self,
                first = out(reg) _,
                second = out(reg) _,
                options(nostack, preserves_flags)
            );
        }
    }

    /// Carica i registri nel processore corrente.
    pub fn restore(&self) {
        // SAFETY: il kernel non usa questi registri. L'area contiene valori scritti da `save` oppure quelli iniziali.
        unsafe {
            asm!(
                ".arch_extension fp",
                ".arch_extension simd",
                "ldp q0, q1, [{area}]",
                "ldp q2, q3, [{area}, #32]",
                "ldp q4, q5, [{area}, #64]",
                "ldp q6, q7, [{area}, #96]",
                "ldp q8, q9, [{area}, #128]",
                "ldp q10, q11, [{area}, #160]",
                "ldp q12, q13, [{area}, #192]",
                "ldp q14, q15, [{area}, #224]",
                "ldp q16, q17, [{area}, #256]",
                "ldp q18, q19, [{area}, #288]",
                "ldp q20, q21, [{area}, #320]",
                "ldp q22, q23, [{area}, #352]",
                "ldp q24, q25, [{area}, #384]",
                "ldp q26, q27, [{area}, #416]",
                "ldp q28, q29, [{area}, #448]",
                "ldp q30, q31, [{area}, #480]",
                "ldr {first}, [{area}, #512]",
                "ldr {second}, [{area}, #520]",
                "msr fpcr, {first}",
                "msr fpsr, {second}",
                ".arch_extension nosimd",
                ".arch_extension nofp",
                area = in(reg) &raw const *self,
                first = out(reg) _,
                second = out(reg) _,
                options(readonly, nostack, preserves_flags)
            );
        }
    }
}

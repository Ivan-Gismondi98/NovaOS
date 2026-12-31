//! Parti di [`crate::foreign`] che dipendono da x86-64.

use core::arch::{asm, naked_asm};

use crate::foreign::{answer, count_interruption};

/// Funzione che mette 39 in `rax`, esegue `syscall` e ritorna.
pub(crate) const CODE: [u8; 10] = [0x48, 0xc7, 0xc0, 39, 0, 0, 0, 0x0f, 0x05, 0xc3];
/// Funzione che restituisce 42.
pub(crate) const ANSWER: [u8; 6] = [0xb8, 42, 0, 0, 0, 0xc3];
/// Riceve le istruzioni `syscall`: registri e stack tornano quelli di prima, tranne `rax`.
#[unsafe(naked)]
pub(crate) unsafe extern "C" fn receive() {
    naked_asm!(
        "push r11",
        "push rcx",
        "push rdi",
        "push rsi",
        "push rdx",
        "push r10",
        "push r8",
        "push r9",
        "mov rsi, rdi",
        "mov rdi, rax",
        "mov rdx, r11",
        "call {answer}",
        "pop r9",
        "pop r8",
        "pop r10",
        "pop rdx",
        "pop rsi",
        "pop rdi",
        "pop rcx",
        "pop rsp",
        "jmp rcx",
        answer = sym answer,
    )
}

/// Riceve le interruzioni: tutti i registri tornano quelli di prima.
#[unsafe(naked)]
pub(crate) unsafe extern "C" fn receive_interruption() {
    naked_asm!(
        "sub rsp, 16",
        "push rax",
        "push rcx",
        "push rdx",
        "push rsi",
        "push rdi",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "lea rdi, [rsp + 72]",
        "sub rsp, 8",
        "call {answer}",
        "add rsp, 8",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop rcx",
        "pop rax",
        "popfq",
        "pop rsp",
        // Oltre ai byte sotto lo stack che il programma può usare senza spostarlo.
        "ret 128",
        answer = sym answer_interruption,
    )
}

/// Sullo stack di prima lascia l'indirizzo da cui riprendere.
extern "C" fn answer_interruption(target: &mut [u64; 2]) {
    let position = count_interruption();
    let stack = position.stack - 136;
    // SAFETY: lo stack del programma interrotto prosegue sotto i byte che può usare senza spostarlo.
    unsafe {
        core::ptr::with_exposed_provenance_mut::<u64>(stack as usize).write(position.instruction)
    };
    *target = [position.flags, stack];
}

/// Funzione che attende un valore all'indirizzo in `rdi` senza chiamare il sistema, poi restituisce la somma di
/// due registri che nessuna funzione conserva:
/// `mov ecx, 40`, `mov r11d, 2`, `cmp qword ptr [rdi], 0`, `je` indietro, `lea rax, [rcx + r11]`, `ret`.
pub(crate) const LOOP: [u8; 22] = [
    0xb9, 40, 0, 0, 0, 0x41, 0xbb, 2, 0, 0, 0, 0x48, 0x83, 0x3f, 0, 0x74, 0xfa, 0x4a, 0x8d, 0x04,
    0x19, 0xc3,
];

/// Errore di [`resume_nowhere`].
pub(crate) const RESUME_ERROR: u8 = 13;

/// Su ARM64 il kernel riprende il programma da un punto indicato nella sua memoria. Qui quel numero non esiste.
pub(crate) fn resume_nowhere() {
    // SAFETY: il processo termina qui.
    unsafe { asm!("int 0x81") };
}

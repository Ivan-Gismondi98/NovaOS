//! Parti di [`crate::foreign`] che dipendono da ARM64.

use core::arch::{asm, naked_asm};

use nova_rt::RESUME;
use nova_rt::placed::{Position, interrupted};

use crate::foreign::{answer, count_interruption};

/// Funzione che esegue `svc #0` e ritorna: `mov w8, #39`, `svc #0`, `ret`.
pub(crate) const CODE: [u8; 12] = [
    0xe8, 0x04, 0x80, 0x52, 0x01, 0x00, 0x00, 0xd4, 0xc0, 0x03, 0x5f, 0xd6,
];
/// Funzione che restituisce 42: `mov w0, #42`, `ret`.
pub(crate) const ANSWER: [u8; 8] = [0x40, 0x05, 0x80, 0x52, 0xc0, 0x03, 0x5f, 0xd6];
/// Funzione che attende un valore all'indirizzo in `x0` senza chiamare il sistema, poi restituisce la somma di due
/// registri che nessuna funzione conserva:
/// `mov w9, #40`, `mov w10, #2`, `ldr x11, [x0]`, `cbz x11` indietro, `add x0, x9, x10`, `ret`.
pub(crate) const LOOP: [u8; 24] = [
    0x09, 0x05, 0x80, 0x52, 0x4a, 0x00, 0x80, 0x52, 0x0b, 0x00, 0x40, 0xf9, 0xeb, 0xff, 0xff, 0xb4,
    0x20, 0x01, 0x0a, 0x8b, 0xc0, 0x03, 0x5f, 0xd6,
];

/// Registri che una funzione può cambiare, da `x0` a `x18` e `x30`, poi la posizione da cui il programma riprende.
const REGISTERS: usize = 20;
const SIZE: usize = 8 * (REGISTERS + 4);

/// Salva i registri, li passa alla funzione indicata e riprende il programma dalla posizione che questa ha scritto.
macro_rules! answer_program {
    ($answer:path) => {
        naked_asm!(
            "sub sp, sp, #{size}",
            ".irp register, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18",
            "str x\\register, [sp, #8 * \\register]",
            ".endr",
            "str x30, [sp, #8 * 19]",
            "mov x0, sp",
            "add x1, sp, #{position}",
            "bl {answer}",
            ".irp register, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18",
            "ldr x\\register, [sp, #8 * \\register]",
            ".endr",
            "ldr x30, [sp, #8 * 19]",
            "add sp, sp, #{position}",
            "svc #{resume}",
            "udf #0",
            size = const SIZE,
            position = const 8 * REGISTERS,
            resume = const RESUME,
            answer = sym $answer,
        )
    };
}

/// Riceve le istruzioni `svc #0`: tutti i registri tornano quelli di prima, tranne `x0`.
#[unsafe(naked)]
pub(crate) unsafe extern "C" fn receive() {
    answer_program!(answer_call)
}

/// Riceve le interruzioni: tutti i registri tornano quelli di prima.
#[unsafe(naked)]
pub(crate) unsafe extern "C" fn receive_interruption() {
    answer_program!(answer_interruption)
}

fn words(position: Position) -> [u64; 3] {
    [position.instruction, position.stack, position.flags]
}

extern "C" fn answer_call(registers: &mut [u64; REGISTERS], target: &mut [u64; 3]) {
    let position = interrupted();
    registers[0] = answer(registers[8], registers[0], position.stack);
    *target = words(position);
}

extern "C" fn answer_interruption(_registers: &mut [u64; REGISTERS], target: &mut [u64; 3]) {
    *target = words(count_interruption());
}

/// Errore di [`resume_nowhere`].
pub(crate) const RESUME_ERROR: u8 = super::CALL_ERROR;

/// Chiede di riprendere da una posizione che il kernel non può leggere.
pub(crate) fn resume_nowhere() {
    // SAFETY: il processo termina qui.
    unsafe { asm!("mov sp, {}", "svc #{}", in(reg) 0_u64, const RESUME, options(noreturn)) };
}

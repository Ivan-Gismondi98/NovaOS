//! Codice scritto dal programma. Le istruzioni `svc #0` non si possono ancora ricevere.

use nova_rt::placed::redirect_calls;
use nova_rt::{CallError, PlacedAccess};

use crate::ipc::{expect, ok};
use crate::placed::{EXECUTE, WRITE, run_code, write_code};

/// Funzione che esegue `svc #0` e ritorna: `mov w8, #39`, `svc #0`, `ret`.
pub(crate) const CODE: [u8; 12] = [
    0xe8, 0x04, 0x80, 0x52, 0x01, 0x00, 0x00, 0xd4, 0xc0, 0x03, 0x5f, 0xd6,
];
/// Funzione che restituisce 42.
pub(crate) const ANSWER: [u8; 8] = returning(42);

/// Funzione che restituisce `value`: `mov w0, #value`, `ret`.
const fn returning(value: u16) -> [u8; 8] {
    let [first, second, third, fourth] = (0x5280_0000 | (value as u32) << 5).to_le_bytes();
    [first, second, third, fourth, 0xc0, 0x03, 0x5f, 0xd6]
}

/// Controlla che il processore esegua sempre l'ultimo codice scritto, e che il kernel rifiuti di consegnare le chiamate al
/// programma invece di fingere. `change` cambia i permessi della memoria, che alla fine contiene [`CODE`].
pub(crate) fn check(change: &dyn Fn(PlacedAccess) -> Result<(), CallError>) {
    for value in 0..500 {
        ok(change(WRITE));
        write_code(returning(value));
        ok(change(EXECUTE));
        assert!(run_code(0) == value.into(), "codice precedente");
    }
    let entry = check as *const () as usize;
    // SAFETY: il kernel rifiuta la richiesta, quindi nulla cambia.
    expect(unsafe { redirect_calls(entry, entry) }, CallError::Address);
    ok(change(WRITE));
    write_code(CODE);
    ok(change(EXECUTE));
}

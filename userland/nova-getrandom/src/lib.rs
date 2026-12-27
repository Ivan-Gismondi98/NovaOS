//! Numeri casuali su NOVA OS, per le librerie che li chiedono a `getrandom` 0.3 o 0.4.
//!
//! La compilazione dei programmi sceglie questa funzione con `getrandom_backend="custom"`: vedere `std_library.rs` in
//! `tools/nova-dev` e `kit.rs` in `tools/nova-sdk`. Un programma la contiene se una sua libreria scrive
//! `use nova_getrandom as _;`. Altrove questo crate è vuoto.

#![no_std]
#![cfg(target_os = "nova")]

use core::slice;

use getrandom::Error;

/// Restituisce un errore, senza dati, se il processore non offre numeri casuali.
///
/// # Safety
///
/// `target` deve indicare `length` byte in cui scrivere, come garantisce `getrandom`.
#[allow(unsafe_code)]
// SAFETY: nome e forma richiesti da `getrandom`, e nessun altro programma li definisce.
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(
    target: *mut u8,
    length: usize,
) -> Result<(), Error> {
    // SAFETY: `getrandom` garantisce che si possa scrivere, ma non che i byte abbiano un valore:
    // prima si azzerano.
    let target = unsafe {
        target.write_bytes(0, length);
        slice::from_raw_parts_mut(target, length)
    };
    nova_rt::random(target).map_err(|_| Error::UNSUPPORTED)
}

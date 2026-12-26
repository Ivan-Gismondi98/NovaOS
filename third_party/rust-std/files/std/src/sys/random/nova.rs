//! Numeri casuali dal processore. Un servizio del sistema arriverà con le fasi successive.

use crate::arch::asm;
use crate::arch::x86_64::{__cpuid, _rdtsc};
use crate::ptr;

fn is_available() -> bool {
    const RDRAND: u32 = 1 << 30;
    __cpuid(1).ecx & RDRAND != 0
}

/// Un numero dal generatore del processore, che può non averne di pronti.
fn next() -> Option<u64> {
    for _ in 0..32 {
        let value: u64;
        let ready: u8;
        // SAFETY: chi chiama ha controllato che l'istruzione esista. Non usa memoria.
        unsafe {
            asm!("rdrand {}", "setc {}", out(reg) value, out(reg_byte) ready, options(nomem, nostack));
        }
        if ready != 0 {
            return Some(value);
        }
    }
    None
}

pub fn fill_bytes(bytes: &mut [u8]) {
    assert!(is_available(), "this machine has no random number generator");
    for part in bytes.chunks_mut(8) {
        let value = next().expect("the random number generator is not working");
        part.copy_from_slice(&value.to_ne_bytes()[..part.len()]);
    }
}

pub fn hashmap_random_keys() -> (u64, u64) {
    if is_available()
        && let (Some(first), Some(second)) = (next(), next())
    {
        return (first, second);
    }
    // Senza generatore: indirizzi scelti dal kernel e contatore dei cicli. Rende difficile prevedere
    // le collisioni, non impossibile.
    let stack = 0u8;
    let heap = Box::new(0u8);
    // SAFETY: il kernel permette di leggere il contatore.
    let cycles = unsafe { _rdtsc() };
    let first = ptr::from_ref(&stack).addr() as u64 ^ cycles.rotate_left(32);
    (first, ptr::from_ref(&*heap).addr() as u64 ^ cycles)
}

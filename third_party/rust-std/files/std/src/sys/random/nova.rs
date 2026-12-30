//! Numeri casuali dal processore o, se non ne offre, dal kernel.

use crate::ptr;

pub fn fill_bytes(bytes: &mut [u8]) {
    nova_rt::random(bytes).expect("this machine has no random number generator");
}

pub fn hashmap_random_keys() -> (u64, u64) {
    let mut keys = [0; 16];
    if nova_rt::random(&mut keys).is_ok() {
        let [first, second] = [0, 8].map(|start| {
            let mut key = [0; 8];
            key.copy_from_slice(&keys[start..start + 8]);
            u64::from_ne_bytes(key)
        });
        return (first, second);
    }
    // Senza generatore: indirizzi scelti dal kernel e contatore dei cicli o, su ARM64, tempo dall'avvio. Rende difficile prevedere
    // le collisioni, non impossibile.
    let stack = 0u8;
    let heap = Box::new(0u8);
    let cycles = elapsed();
    let first = ptr::from_ref(&stack).addr() as u64 ^ cycles.rotate_left(32);
    (first, ptr::from_ref(&*heap).addr() as u64 ^ cycles)
}

#[cfg(target_arch = "x86_64")]
fn elapsed() -> u64 {
    // SAFETY: il kernel permette di leggere il contatore.
    unsafe { crate::arch::x86_64::_rdtsc() }
}

/// Su ARM64 il kernel non lascia leggere il contatore ai programmi.
#[cfg(not(target_arch = "x86_64"))]
fn elapsed() -> u64 {
    nova_rt::now().as_nanos() as u64
}

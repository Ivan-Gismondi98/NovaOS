//! Registri di configurazione del processore (MSR).

use core::arch::asm;

/// # Safety
///
/// Il registro deve esistere.
pub(super) unsafe fn read(register: u32) -> u64 {
    let (low, high): (u32, u32);
    // SAFETY: garantito da chi chiama.
    unsafe {
        asm!("rdmsr", in("ecx") register, out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags));
    }
    u64::from(high) << 32 | u64::from(low)
}

/// # Safety
///
/// Il registro deve esistere e il valore non deve violare le garanzie su cui conta il kernel.
pub(super) unsafe fn write(register: u32, value: u64) {
    // SAFETY: garantito da chi chiama.
    unsafe {
        asm!("wrmsr", in("ecx") register, in("eax") value as u32, in("edx") (value >> 32) as u32, options(nostack, preserves_flags));
    }
}

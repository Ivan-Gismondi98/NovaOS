//! Porte di I/O.

use core::arch::asm;

/// # Safety
///
/// La scrittura non deve avere effetti che violano la sicurezza della memoria, per esempio
/// avviare un trasferimento DMA.
pub(super) unsafe fn write(port: u16, value: u8) {
    // SAFETY: gli effetti sul dispositivo sono responsabilità di chi chiama.
    unsafe { asm!("out dx, al", in("dx") port, in("al") value, options(nostack, preserves_flags)) };
}

/// # Safety
///
/// Come per [`write`]: anche una lettura può modificare lo stato di un dispositivo.
pub(super) unsafe fn read(port: u16) -> u8 {
    let value;
    // SAFETY: gli effetti sul dispositivo sono responsabilità di chi chiama.
    unsafe { asm!("in al, dx", in("dx") port, out("al") value, options(nostack, preserves_flags)) };
    value
}

/// # Safety
///
/// Come per [`write`].
pub(super) unsafe fn write_u16(port: u16, value: u16) {
    // SAFETY: garantito da chi chiama.
    unsafe { asm!("out dx, ax", in("dx") port, in("ax") value, options(nostack, preserves_flags)) };
}

/// # Safety
///
/// Come per [`read`].
pub(super) unsafe fn read_u16(port: u16) -> u16 {
    let value;
    // SAFETY: garantito da chi chiama.
    unsafe { asm!("in ax, dx", out("ax") value, in("dx") port, options(nostack, preserves_flags)) };
    value
}

/// # Safety
///
/// Come per [`read`].
pub(super) unsafe fn read_u32(port: u16) -> u32 {
    let value;
    // SAFETY: gli effetti sul dispositivo sono responsabilità di chi chiama.
    unsafe {
        asm!("in eax, dx", in("dx") port, out("eax") value, options(nostack, preserves_flags))
    };
    value
}

/// # Safety
///
/// Come per [`write`].
pub(super) unsafe fn write_u32(port: u16, value: u32) {
    // SAFETY: garantito da chi chiama.
    unsafe {
        asm!("out dx, eax", in("dx") port, in("eax") value, options(nostack, preserves_flags));
    };
}

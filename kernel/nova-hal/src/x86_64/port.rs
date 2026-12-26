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

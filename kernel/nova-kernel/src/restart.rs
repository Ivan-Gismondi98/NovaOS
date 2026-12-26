//! Riavvio del computer.

use core::sync::atomic::{AtomicU32, Ordering};

use nova_acpi::ResetRegister;

/// Registro indicato dal firmware: presenza, valore e porta.
static REGISTER: AtomicU32 = AtomicU32::new(0);
const PRESENT: u32 = 1 << 24;

pub(crate) fn init(register: Option<ResetRegister>) {
    if let Some(ResetRegister { port, value }) = register {
        let packed = PRESENT | u32::from(value) << 16 | u32::from(port);
        REGISTER.store(packed, Ordering::Relaxed);
    }
}

/// Va chiamata quando il programma iniziale è finito: nessun altro programma è attivo e i dischi hanno
/// salvato tutto.
pub(crate) fn now() -> ! {
    println!("Riavvio del computer");
    let packed = REGISTER.load(Ordering::Relaxed);
    let register = (packed & PRESENT != 0).then_some((packed as u16, (packed >> 16) as u8));
    nova_hal::stop_other_processors();
    // SAFETY: il registro viene dalla tabella del firmware.
    unsafe { nova_hal::restart(register) }
}

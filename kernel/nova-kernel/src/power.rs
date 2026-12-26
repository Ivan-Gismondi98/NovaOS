//! Riavvio e spegnimento del computer.
//!
//! Vanno chiesti quando il programma iniziale è finito: nessun altro programma è attivo e i dischi hanno
//! salvato tutto.

use nova_acpi::{PowerOff, ResetRegister};
use nova_hal::Lock;

/// Registri indicati dal firmware.
struct Registers {
    reset: Option<ResetRegister>,
    power_off: Option<PowerOff>,
}

static REGISTERS: Lock<Registers> = Lock::new(Registers {
    reset: None,
    power_off: None,
});

pub(crate) fn init(reset: Option<ResetRegister>, power_off: Option<PowerOff>) {
    *REGISTERS.lock() = Registers { reset, power_off };
}

pub(crate) fn restart() -> ! {
    println!("Riavvio del computer");
    let reset = REGISTERS.lock().reset;
    let register = reset.map(|register| (register.port, register.value));
    nova_hal::stop_other_processors();
    // SAFETY: il registro viene dalla tabella del firmware.
    unsafe { nova_hal::restart(register) }
}

pub(crate) fn off() -> ! {
    println!("Spegnimento del computer");
    let power_off = REGISTERS.lock().power_off;
    if let Some(PowerOff {
        ports,
        kinds,
        enable,
    }) = power_off
    {
        nova_hal::stop_other_processors();
        // SAFETY: registri e valori vengono dalle tabelle del firmware.
        unsafe { nova_hal::power_off(ports, kinds, enable) };
    }
    println!("Si può spegnere il computer.");
    nova_hal::halt()
}

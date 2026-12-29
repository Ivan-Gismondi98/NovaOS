//! Riavvio e spegnimento del computer.
//!
//! Li esegue il firmware su ARM64, registri descritti dal firmware su x86-64. Vanno chiesti quando il programma iniziale è finito: nessun altro programma è attivo e i dischi hanno
//! salvato tutto.

use nova_acpi::{PowerOff, ResetRegister};
use nova_hal::{FirmwareCalls, Lock, PowerRegisters};

use crate::acpi::AcpiTables;

/// Registri indicati dal firmware.
struct Registers {
    reset: Option<ResetRegister>,
    power_off: Option<PowerOff>,
}

static REGISTERS: Lock<Registers> = Lock::new(Registers {
    reset: None,
    power_off: None,
});

pub(crate) fn init(tables: &AcpiTables<'_>) {
    *REGISTERS.lock() = Registers {
        reset: tables.reset,
        power_off: tables.power_off,
    };
    nova_hal::set_firmware_calls(tables.firmware_calls.map(|calls| {
        if calls.uses_hypervisor {
            FirmwareCalls::Hypervisor
        } else {
            FirmwareCalls::SecureMonitor
        }
    }));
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
    let registers = power_off.map(|power_off| PowerRegisters {
        ports: power_off.ports,
        kinds: power_off.kinds,
        enable: power_off.enable,
    });
    // SAFETY: registri e valori vengono dalle tabelle del firmware. Nessun programma usa più i dispositivi.
    unsafe { nova_hal::power_off(registers) };
    println!("Si può spegnere il computer.");
    nova_hal::halt()
}

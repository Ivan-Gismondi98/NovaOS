//! Implementazione per x86-64.

mod port;
mod serial;

use core::arch::asm;

pub use serial::SerialPort;

use crate::Outcome;

/// Porta del dispositivo `isa-debug-exit` di QEMU, configurata da tools/nova-dev.
const DEBUG_EXIT: u16 = 0xf4;

/// Ferma il processore per sempre.
pub fn halt() -> ! {
    loop {
        // SAFETY: disabilitare gli interrupt e fermarsi non tocca la memoria. Il ciclo copre gli
        // interrupt non mascherabili, che possono risvegliare il processore.
        unsafe { asm!("cli", "hlt", options(nomem, nostack)) };
    }
}

/// Chiude QEMU comunicando l'esito, poi si ferma. Da usare solo nelle prove: su una macchina
/// reale la porta potrebbe appartenere a un altro dispositivo.
pub fn exit_emulator(outcome: Outcome) -> ! {
    // QEMU termina con il codice (valore * 2) + 1, che tools/nova-dev si aspetta.
    let value = match outcome {
        Outcome::Success => 0x10,
        Outcome::Failure => 0x11,
    };
    // SAFETY: chi chiama ha chiesto una prova in QEMU, dove la porta chiude soltanto l'emulatore.
    unsafe { port::write(DEBUG_EXIT, value) };
    halt()
}

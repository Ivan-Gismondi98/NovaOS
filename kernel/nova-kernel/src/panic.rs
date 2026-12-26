//! Gestione dei panic: messaggio sulla seriale, poi arresto.

use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};

use nova_hal::Outcome;

static EXIT_EMULATOR: AtomicBool = AtomicBool::new(false);
static PANICKING: AtomicBool = AtomicBool::new(false);

/// Durante una prova un panic chiude QEMU con esito negativo, invece di fermare la macchina.
pub(crate) fn exit_emulator_on_panic() {
    EXIT_EMULATOR.store(true, Ordering::Relaxed);
}

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    // Un secondo panic può nascere solo mentre si scrive il primo: non si riprova.
    if !PANICKING.swap(true, Ordering::Relaxed) {
        println!("[PANIC] {info}");
    }
    if EXIT_EMULATOR.load(Ordering::Relaxed) {
        nova_hal::exit_emulator(Outcome::Failure);
    }
    nova_hal::halt()
}

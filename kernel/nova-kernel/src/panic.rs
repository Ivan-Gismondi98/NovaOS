//! Gestione dei panic: messaggio sulla seriale e sullo schermo, poi arresto.

use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use nova_hal::Outcome;

use crate::{boot_screen, console};

static EXIT_EMULATOR: AtomicBool = AtomicBool::new(false);
/// Processore che ha segnalato il primo panic, contando da uno.
static PANICKING: AtomicUsize = AtomicUsize::new(0);

/// Durante una prova un panic chiude QEMU con esito negativo, invece di fermare la macchina.
pub(crate) fn exit_emulator_on_panic() {
    EXIT_EMULATOR.store(true, Ordering::Relaxed);
}

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    // Con un solo processore il suo numero può non essere ancora disponibile.
    let current = if nova_hal::online_processors() > 1 {
        nova_hal::processor_index() + 1
    } else {
        1
    };
    match PANICKING.compare_exchange(0, current, Ordering::Relaxed, Ordering::Relaxed) {
        Ok(_) => {
            // Fermati gli altri, nessuno può alterare lo stato o il messaggio.
            nova_hal::stop_other_processors();
            console::print_now(format_args!("{} {info}\n", boot_screen::PROBLEM_MARK));
            boot_screen::show_failure();
        }
        // Un secondo panic sullo stesso processore nasce mentre si scrive il primo: non si riprova.
        Err(first) if first == current => {}
        // Il messaggio lo scrive l'altro processore.
        Err(_) => nova_hal::halt(),
    }
    if EXIT_EMULATOR.load(Ordering::Relaxed) {
        nova_hal::exit_emulator(Outcome::Failure);
    }
    nova_hal::halt()
}

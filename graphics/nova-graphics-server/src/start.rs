//! Avvio senza libreria standard, come gli altri servizi.

#![expect(
    unsafe_code,
    reason = "il kernel avvia il programma da una funzione con un nome stabilito"
)]

use core::arch::naked_asm;
use core::panic::PanicInfo;

use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle};
use nova_service::Manager;

use crate::server;

/// Codice di uscita dopo un errore.
const FAILURE: u32 = 1;
/// Lo stesso degli altri programmi.
const PANIC_EXIT_CODE: u32 = 101;

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    let Some(manager) = Handle::from_raw(manager) else {
        panic!("canale del gestore assente");
    };
    match server::run(Manager::new(Channel(manager))) {
        Ok(()) => nova_rt::exit(0),
        Err(error) => {
            log!("Servizio grafico interrotto: {error:?}");
            nova_rt::exit(FAILURE)
        }
    }
}

#[panic_handler]
fn on_panic(info: &PanicInfo<'_>) -> ! {
    if let Some(location) = info.location() {
        log!("[PANIC] {location}: {}", info.message());
    }
    nova_rt::exit(PANIC_EXIT_CODE)
}

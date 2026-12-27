//! Lettore dello schermo la cui voce scrive nel registro ciò che direbbe. Si interrompe quando deve dire [`FAULT`].

#![no_std]
#![no_main]

use core::arch::naked_asm;
use core::convert::Infallible;

use nova_rt::heap::Heap;
use nova_screen_reader::{ScreenReader, Voice};
use nova_service::{Manager, Resources};

/// Parola che provoca il guasto.
const FAULT: &str = "guasto";

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<ScreenReader<Written>>(manager)
}

struct Written;

impl Voice for Written {
    type Error = Infallible;

    fn new(_: Resources) -> Result<Self, Infallible> {
        Ok(Self)
    }

    fn say(&mut self, _: &mut Manager, text: &str) -> bool {
        let is_written = nova_rt::log_format(format_args!("Voce: «{text}»")).is_ok();
        if text.contains(FAULT) {
            nova_rt::exit(1);
        }
        is_written
    }

    fn stop(&mut self) {
        let _ = nova_rt::log("Voce: silenzio");
    }
}

//! Avvio del NOVA Gesture Manager.

#![no_std]
#![no_main]

use core::arch::naked_asm;

use nova_gesture_manager::GestureManager;
use nova_rt::heap::Heap;

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<GestureManager>(manager)
}

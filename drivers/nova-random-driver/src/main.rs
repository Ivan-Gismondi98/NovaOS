//! Avvio del driver del generatore di numeri casuali virtuale.

#![no_std]
#![no_main]

use core::arch::naked_asm;

use nova_random_driver::RandomDriver;

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<RandomDriver>(manager)
}

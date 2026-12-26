//! Avvio del driver dei dispositivi di input virtuali.

#![no_std]
#![no_main]

use core::arch::naked_asm;

use nova_input_driver::InputDriver;

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<InputDriver>(manager)
}

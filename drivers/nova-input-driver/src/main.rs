//! Avvio del driver dei dispositivi di input virtuali.

#![no_std]
#![no_main]

use nova_input_driver::InputDriver;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<InputDriver>(manager)
}

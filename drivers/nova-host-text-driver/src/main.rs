//! Avvio del driver degli appunti condivisi.

#![no_std]
#![no_main]

use nova_host_text_driver::HostTextDriver;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<HostTextDriver>(manager)
}

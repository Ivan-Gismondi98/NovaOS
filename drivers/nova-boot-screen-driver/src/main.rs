//! Avvio del driver dello schermo di avvio.

#![no_std]
#![no_main]

use nova_boot_screen_driver::BootScreenDriver;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<BootScreenDriver>(manager)
}

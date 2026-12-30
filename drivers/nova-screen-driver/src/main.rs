//! Avvio del driver della scheda grafica virtuale.

#![no_std]
#![no_main]

use nova_screen_driver::ScreenDriver;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<ScreenDriver>(manager)
}

//! Avvio del driver del generatore di numeri casuali virtuale.

#![no_std]
#![no_main]

use nova_random_driver::RandomDriver;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<RandomDriver>(manager)
}

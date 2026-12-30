//! Avvio del driver della radio simulata.

#![no_std]
#![no_main]

use nova_simulated_radio::SimulatedRadio;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<SimulatedRadio>(manager)
}

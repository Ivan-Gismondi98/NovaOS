//! Avvio del driver del controller SATA.

#![no_std]
#![no_main]

use nova_sata_driver::SataDriver;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<SataDriver>(manager)
}

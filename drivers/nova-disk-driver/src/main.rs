//! Avvio del driver del disco virtuale.

#![no_std]
#![no_main]

use nova_disk_driver::DiskDriver;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<DiskDriver>(manager)
}

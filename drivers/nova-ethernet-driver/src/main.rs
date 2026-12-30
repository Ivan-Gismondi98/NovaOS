//! Avvio del driver delle schede di rete.

#![no_std]
#![no_main]

use nova_ethernet_driver::EthernetDriver;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<EthernetDriver>(manager)
}

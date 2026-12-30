//! Avvio del driver della scheda Wi-Fi.

#![no_std]
#![no_main]

use nova_wireless_driver::WirelessCard;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<WirelessCard>(manager)
}

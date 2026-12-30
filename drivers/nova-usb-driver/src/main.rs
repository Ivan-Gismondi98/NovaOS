//! Avvio del driver dei controller USB.

#![no_std]
#![no_main]

use nova_usb_driver::UsbDriver;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<UsbDriver>(manager)
}

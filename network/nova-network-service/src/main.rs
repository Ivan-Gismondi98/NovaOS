//! Programma del servizio di rete.

#![no_std]
#![no_main]

use nova_network_service::Network;
use nova_rt::heap::Heap;

#[global_allocator]
static HEAP: Heap = Heap::new();

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<Network>(manager)
}

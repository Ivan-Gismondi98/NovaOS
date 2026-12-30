//! Avvio del NOVA Gesture Manager.

#![no_std]
#![no_main]

use nova_gesture_manager::GestureManager;
use nova_rt::heap::Heap;

#[global_allocator]
static HEAP: Heap = Heap::new();

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<GestureManager>(manager)
}

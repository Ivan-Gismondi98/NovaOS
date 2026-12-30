//! Avvio del driver delle schede audio.

#![no_std]
#![no_main]

use nova_sound_driver::SoundDriver;

nova_rt::entry_point!(start);

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<SoundDriver>(manager)
}

//! Servizio audio: unico programma che usa la scheda audio. Unisce i suoni dei programmi, ne regola il
//! volume e concede il microfono solo a chi ha il permesso.
//!
//! I programmi vi accedono con `nova-audio-client`. Se una scheda si ferma si passa a
//! un'altra; senza schede i programmi continuano, in silenzio, finché non ne torna una.

#![no_std]
#![no_main]

extern crate alloc;

mod cards;
mod sound;

use core::arch::naked_asm;
use core::time::Duration;

use nova_audio_protocol::{Access, PROTOCOL};
use nova_rt::heap::Heap;
use nova_rt::ipc::Handle;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
use sound::{Problem, Sound};

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<Sound>(manager)
}

impl Service for Sound {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    /// Numero del programma.
    type Client = u32;
    type Error = Problem;

    /// Ogni risorsa è un canale verso il driver di una scheda.
    fn start(_: &mut Manager, cards: Resources) -> Result<Self, Problem> {
        Self::open(cards)
    }

    fn needs_resources(&mut self) -> bool {
        self.cards.take_request()
    }

    fn renew(&mut self, cards: Resources) {
        self.give(cards);
    }

    fn connect(&mut self, _: &str) -> Option<u32> {
        // Chi è collegato dal gestore può tutto: i limiti li decide chi consegna un canale ad altri.
        Some(self.programs.add(None, Access::ALL))
    }

    fn handle(
        &mut self,
        _: &mut Manager,
        client: &mut u32,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<u32>, Problem> {
        self.answer(*client, request, buffer)
    }

    fn disconnect(&mut self, client: u32) {
        self.remove(client);
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        self.objects()
    }

    fn timeout(&mut self) -> Option<Duration> {
        self.next_work()
    }

    fn update(&mut self) -> Result<(), Problem> {
        self.work();
        Ok(())
    }
}

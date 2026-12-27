//! Servizio audio: unico programma che usa la scheda audio. Unisce i suoni dei programmi, ne regola il
//! volume e concede il microfono solo a chi ha il permesso.
//!
//! I programmi vi accedono con `nova-audio-client`. Se una scheda si ferma si passa a
//! un'altra; senza schede i programmi continuano, in silenzio, finché non ne torna una.
//! Cuffie, casse e microfoni USB si usano appena collegati, al posto della scheda del computer.

#![no_std]

extern crate alloc;

mod cards;
mod sound;

use core::time::Duration;

use nova_audio_protocol::{Access, PROTOCOL};
use nova_rt::ipc::Handle;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

pub use sound::{Problem, Sound};

impl Service for Sound {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    /// Numero del programma.
    type Client = u32;
    type Error = Problem;

    /// La prima risorsa raggruppa i driver USB, che consegnano le schede quando si collegano. Le altre sono canali verso
    /// i driver delle schede del computer.
    fn start(_: &mut Manager, resources: Resources) -> Result<Self, Problem> {
        Self::open(resources)
    }

    fn needs_resources(&mut self) -> bool {
        self.cards.take_request()
    }

    fn renew(&mut self, resources: Resources) {
        self.cards.give(resources);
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

    fn signaled(&mut self, event: usize) {
        self.cards.signaled(event);
    }

    fn timeout(&mut self) -> Option<Duration> {
        self.next_work()
    }

    fn update(&mut self, _: &mut Manager) -> Result<(), Problem> {
        self.work();
        Ok(())
    }
}

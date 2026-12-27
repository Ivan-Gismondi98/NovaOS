//! Servizio di rete: unico programma che usa la scheda di rete e ne interpreta i pacchetti.
//!
//! I programmi vi accedono con `nova-net-client`. Se la scheda si ferma, o viene tolta, il servizio continua e ne
//! attende un'altra: nel frattempo è come se il cavo fosse scollegato.

#![no_std]
#![no_main]

extern crate alloc;

mod card;
mod connection;
mod guard;
mod messages;
mod network;

use core::arch::naked_asm;
use core::time::Duration;

use network::{Client, Network};
use nova_net_protocol::{Access, PROTOCOL};
use nova_rt::CallError;
use nova_rt::heap::Heap;
use nova_rt::ipc::Handle;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<Network>(manager)
}

impl Service for Network {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    type Client = Client;
    type Error = CallError;

    /// L'unica risorsa raggruppa i driver delle schede: nessuno, se non ce n'è una.
    fn start(manager: &mut Manager, [card, ..]: Resources) -> Result<Self, CallError> {
        Self::open(manager, card)
    }

    fn needs_resources(&mut self) -> bool {
        self.needs_card()
    }

    fn renew(&mut self, [card, ..]: Resources) {
        if let Some(card) = card {
            self.use_cards(card);
        }
    }

    fn connect(&mut self, _: &str) -> Option<Client> {
        // Chi è collegato dal gestore ha tutti i permessi: i limiti li decide chi consegna un canale ad altri.
        Some(self.add_client(Access::ALL, None))
    }

    fn handle(
        &mut self,
        _: &mut Manager,
        client: &mut Client,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Client>, CallError> {
        Ok(self.answer(client, request, buffer))
    }

    fn disconnect(&mut self, client: Client) {
        self.remove_client(&client);
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        self.objects()
    }

    fn timeout(&mut self) -> Option<Duration> {
        self.next_work()
    }

    fn update(&mut self, manager: &mut Manager) -> Result<(), CallError> {
        self.work(manager)
    }
}

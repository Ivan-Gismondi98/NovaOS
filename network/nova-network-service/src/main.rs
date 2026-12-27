//! Servizio di rete: unico programma che usa la scheda di rete e ne interpreta i pacchetti.
//!
//! I programmi vi accedono con `nova-net-client`. Se la scheda o i protocolli danno un errore il servizio
//! termina, tutte le connessioni si chiudono e il gestore dei servizi lo riavvia.

#![no_std]
#![no_main]

extern crate alloc;

mod connection;
mod guard;
mod messages;
mod network;

use core::arch::naked_asm;
use core::time::Duration;

use network::{Client, Network, Problem};
use nova_net_protocol::{Access, PROTOCOL};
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
    type Error = Problem;

    /// L'unica risorsa è un canale verso il driver della scheda.
    fn start(manager: &mut Manager, [card, ..]: Resources) -> Result<Self, Problem> {
        Self::open(manager, card.ok_or(Problem::Card)?)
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
    ) -> Result<Reply<Client>, Problem> {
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

    fn update(&mut self, manager: &mut Manager) -> Result<(), Problem> {
        self.work(manager)
    }
}

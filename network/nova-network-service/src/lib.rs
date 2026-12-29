//! Servizio di rete: unico programma che usa la scheda di rete e ne interpreta i pacchetti.
//!
//! I programmi vi accedono con `nova-net-client`. Se la scheda si ferma, o viene tolta, il servizio continua e ne
//! attende un'altra: nel frattempo è come se il cavo fosse scollegato.

#![no_std]

extern crate alloc;

mod card;
mod connection;
mod guard;
mod messages;
mod names;
mod network;
mod tunnel;

use core::time::Duration;

use network::Client;
use nova_net_protocol::names::TRANSLATOR;
use nova_net_protocol::{Access, PROTOCOL, TUNNEL_SERVICE};
use nova_rt::CallError;
use nova_rt::ipc::Handle;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

pub use network::Network;

impl Service for Network {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = true;
    type Client = Client;
    type Error = CallError;

    /// La prima risorsa raggruppa i driver delle schede: nessuno, se non ce n'è una. L'altra è la cartella del
    /// servizio.
    fn start(manager: &mut Manager, [card, folder, ..]: Resources) -> Result<Self, CallError> {
        Self::open(manager, card, folder)
    }

    fn needs_resources(&mut self) -> bool {
        self.needs_card()
    }

    fn renew(&mut self, [card, ..]: Resources) {
        if let Some(card) = card {
            self.use_cards(card);
        }
    }

    fn connect(&mut self, name: &str) -> Option<Client> {
        // Chi è collegato dal gestore ha tutti i permessi: i limiti li decide chi consegna un canale ad altri.
        let mut client = self.add_client(Access::ALL, None);
        client.is_vpn = name == TUNNEL_SERVICE;
        client.is_translator = name == TRANSLATOR;
        Some(client)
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

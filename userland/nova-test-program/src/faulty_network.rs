//! Servizio di rete vero che si interrompe quando gli si chiede l'indirizzo di un certo nome, scelto da
//! `userland/nova-vpn-test`. I due valori vanno cambiati insieme.

#![no_std]
#![no_main]

use core::arch::naked_asm;
use core::time::Duration;

use nova_net_protocol::Request as Question;
use nova_network_service::Network;
use nova_rt::CallError;
use nova_rt::heap::Heap;
use nova_rt::ipc::Handle;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

#[global_allocator]
static HEAP: Heap = Heap::new();

const FAULT: &str = "guasto.prova";

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<Faulty>(manager)
}

struct Faulty(Network);

impl Service for Faulty {
    const PROTOCOL: u32 = Network::PROTOCOL;
    const HAS_RESOURCES: bool = Network::HAS_RESOURCES;
    type Client = <Network as Service>::Client;
    type Error = CallError;

    fn start(manager: &mut Manager, resources: Resources) -> Result<Self, CallError> {
        Network::start(manager, resources).map(Self)
    }

    fn needs_resources(&mut self) -> bool {
        self.0.needs_resources()
    }

    fn renew(&mut self, resources: Resources) {
        self.0.renew(resources);
    }

    fn connect(&mut self, name: &str) -> Option<Self::Client> {
        self.0.connect(name)
    }

    fn handle(
        &mut self,
        manager: &mut Manager,
        client: &mut Self::Client,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Self::Client>, CallError> {
        let question = Question::decode(request.kind, &buffer[..request.length]);
        if matches!(question, Some(Question::Resolve(name)) if name == FAULT) {
            panic!("guasto richiesto dalla prova");
        }
        self.0.handle(manager, client, request, buffer)
    }

    fn disconnect(&mut self, client: Self::Client) {
        self.0.disconnect(client);
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        self.0.events()
    }

    fn timeout(&mut self) -> Option<Duration> {
        self.0.timeout()
    }

    fn update(&mut self, manager: &mut Manager) -> Result<(), CallError> {
        self.0.update(manager)
    }
}

//! Servizio delle preferenze che si interrompe quando riceve una scelta concordata, prima di eseguirla. La invia
//! `graphics/nova-ui-test`, `preferences.rs`.

#![no_std]
#![no_main]

use core::arch::naked_asm;

use nova_preferences::protocol::Request as Question;
use nova_preferences_service::{Client, Problem, Settings};
use nova_rt::heap::Heap;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

const FAULT: &str = "# guasto";

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<Faulty>(manager)
}

struct Faulty(Settings);

impl Service for Faulty {
    const PROTOCOL: u32 = Settings::PROTOCOL;
    const HAS_RESOURCES: bool = Settings::HAS_RESOURCES;
    type Client = Client;
    type Error = Problem;

    fn start(manager: &mut Manager, resources: Resources) -> Result<Self, Problem> {
        Settings::start(manager, resources).map(Self)
    }

    fn connect(&mut self, name: &str) -> Option<Client> {
        self.0.connect(name)
    }

    fn handle(
        &mut self,
        manager: &mut Manager,
        client: &mut Client,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Client>, Problem> {
        let question = Question::decode(request.kind, &buffer[..request.length]);
        if question == Some(Question::Change(FAULT)) {
            let _ = nova_rt::log("Servizio delle preferenze interrotto dalla prova");
            nova_rt::exit(1);
        }
        self.0.handle(manager, client, request, buffer)
    }
}

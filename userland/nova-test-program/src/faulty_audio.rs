//! Servizio audio vero che si interrompe quando riceve un certo volume generale, scelto da
//! `userland/nova-permissions-test`, `sound_fault.rs`. I due valori vanno cambiati insieme.

#![no_std]
#![no_main]

use core::arch::naked_asm;
use core::time::Duration;

use nova_audio_protocol::{Request as Question, WHOLE};
use nova_audio_service::{Problem, Sound};
use nova_rt::heap::Heap;
use nova_rt::ipc::Handle;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

#[global_allocator]
static HEAP: Heap = Heap::new();

const FAULT: u8 = 13;

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_service::run::<Faulty>(manager)
}

struct Faulty(Sound);

impl Service for Faulty {
    const PROTOCOL: u32 = Sound::PROTOCOL;
    const HAS_RESOURCES: bool = Sound::HAS_RESOURCES;
    type Client = <Sound as Service>::Client;
    type Error = Problem;

    fn start(manager: &mut Manager, cards: Resources) -> Result<Self, Problem> {
        Sound::start(manager, cards).map(Self)
    }

    fn needs_resources(&mut self) -> bool {
        self.0.needs_resources()
    }

    fn renew(&mut self, cards: Resources) {
        self.0.renew(cards);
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
    ) -> Result<Reply<Self::Client>, Problem> {
        if let Some(Question::SetVolume(WHOLE, volume)) =
            Question::decode(request.kind, &buffer[..request.length])
            && volume.level() == FAULT
        {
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

    fn update(&mut self, manager: &mut Manager) -> Result<(), Problem> {
        self.0.update(manager)
    }
}

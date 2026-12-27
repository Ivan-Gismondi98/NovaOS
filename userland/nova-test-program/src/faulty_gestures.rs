//! NOVA Gesture Manager che si interrompe quando cinque dita toccano insieme lo schermo. Le appoggia
//! `tools/nova-dev`, `interaction.rs`.

#![no_std]
#![no_main]

use core::arch::naked_asm;

use nova_gesture_manager::GestureManager;
use nova_gestures::{Recognizer, Request as Question};
use nova_preferences::Error;
use nova_rt::heap::Heap;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

/// Dita che provocano il guasto.
const FAULT: usize = 5;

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

struct Faulty(GestureManager);

impl Service for Faulty {
    const PROTOCOL: u32 = GestureManager::PROTOCOL;
    const HAS_RESOURCES: bool = GestureManager::HAS_RESOURCES;
    type Client = Recognizer;
    type Error = Error;

    fn start(manager: &mut Manager, resources: Resources) -> Result<Self, Error> {
        GestureManager::start(manager, resources).map(Self)
    }

    fn connect(&mut self, name: &str) -> Option<Recognizer> {
        self.0.connect(name)
    }

    fn handle(
        &mut self,
        manager: &mut Manager,
        client: &mut Recognizer,
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Recognizer>, Error> {
        let question = Question::decode(request.kind, &buffer[..request.length]);
        if let Some(Question::Frame(frame)) = question
            && frame.changes.len() == FAULT
        {
            let _ = nova_rt::log("Gesti interrotti dalla prova");
            nova_rt::exit(1);
        }
        self.0.handle(manager, client, request, buffer)
    }
}

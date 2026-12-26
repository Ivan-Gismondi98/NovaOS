//! Driver di input che si interrompe quando l'utente preme F12, come chiede `tools/nova-dev`, `sharing.rs`.

#![no_std]
#![no_main]

use core::arch::naked_asm;

use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_input::{Event, EventKind, reply};
use nova_input_driver::InputDriver;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;

/// F12, nelle tabelle USB HID.
const FAULT: u16 = 0x45;

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<Faulty>(manager)
}

struct Faulty(InputDriver);

impl Driver for Faulty {
    const PROTOCOL: u32 = InputDriver::PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        InputDriver::start(control).map(Self)
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        let reply = self.0.handle(request, buffer)?;
        let is_fault = |data: &[u8; Event::LENGTH]| {
            let expected = EventKind::Key {
                code: FAULT,
                is_pressed: true,
            };
            Event::decode(data).is_some_and(|event| event.kind == expected)
        };
        if reply.kind == reply::EVENTS && buffer[..reply.length].as_chunks().0.iter().any(is_fault)
        {
            return Err(Error::TimedOut);
        }
        Ok(reply)
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.0.disconnect(client)
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        self.0.events()
    }

    fn signaled(&mut self, event: usize) {
        self.0.signaled(event);
    }

    fn update(&mut self) -> Result<(), Error> {
        self.0.update()
    }
}

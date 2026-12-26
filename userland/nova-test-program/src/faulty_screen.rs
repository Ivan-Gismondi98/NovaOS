//! Driver degli schermi con due guasti, che `tools/nova-dev`, `sharing.rs`, provoca portando il puntatore in un
//! angolo: in uno il driver si interrompe, nell'altro dichiara per una volta uno schermo impossibile, che
//! interrompe il servizio grafico. Il secondo schermo risulta sempre più denso di quanto dica QEMU, che ne dichiara
//! di uguali.

#![no_std]
#![no_main]

use core::arch::naked_asm;

use nova_driver::{Driver, Error, MAX_MESSAGE, Reply};
use nova_rt::Rights;
use nova_rt::device::Control;
use nova_rt::ipc::{Event, Handle};
use nova_screen::{Description, Request, reply};
use nova_screen_driver::ScreenDriver;

const DRIVER_FAULT: (u32, u32) = (0, 0);
const SERVICE_FAULT: (u32, u32) = (1279, 0);
/// Lato dello schermo impossibile: un'immagine occuperebbe 4 GiB.
const HUGE: u32 = 32_768;
const DENSITY: u32 = 2;
/// Una scheda con questi schermi si guasta appena la si usa, ogni volta.
const BROKEN_SCREENS: u32 = 3;

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, manager: u64) -> ! {
    nova_driver::run::<Faulty>(manager)
}

struct Faulty {
    driver: ScreenDriver,
    /// Al posto di quello del driver vero, per poterlo segnalare anche da qui.
    changes: Event,
    /// Chi riprende il lavoro ripete l'ultima posizione: il guasto avviene solo quando il puntatore si sposta.
    has_pointer: bool,
    /// Schermo descritto dalla richiesta in corso.
    described: u32,
    is_huge: bool,
}

impl Driver for Faulty {
    const PROTOCOL: u32 = ScreenDriver::PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        Ok(Self {
            driver: ScreenDriver::start(control)?,
            changes: Event::new()?,
            has_pointer: false,
            described: 0,
            is_huge: false,
        })
    }

    fn handle(
        &mut self,
        request: nova_driver::Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply, Error> {
        let decoded = Request::decode(request.kind, &buffer[..request.length]);
        if let Some(Request::Describe(screen)) = decoded {
            self.described = screen;
        }
        if let Some(Request::MoveCursor { screen: 0, x, y }) = decoded
            && core::mem::replace(&mut self.has_pointer, true)
        {
            match (x, y) {
                DRIVER_FAULT => return Err(Error::TimedOut),
                SERVICE_FAULT => {
                    self.is_huge = true;
                    self.changes.signal()?;
                }
                _ => {}
            }
        }
        let mut reply = self.driver.handle(request, buffer)?;
        match reply.kind {
            reply::OPENED => {
                self.has_pointer = false;
                let copy = self.changes.0.duplicate(Rights::WAIT | Rights::TRANSFER)?;
                reply.handles[0] = Some(copy);
            }
            reply::DESCRIPTION => {
                if let Some(mut description) = Description::decode(&buffer[..reply.length]) {
                    if description.screens == BROKEN_SCREENS {
                        return Err(Error::TimedOut);
                    }
                    if self.described == 1 {
                        description.width_mm /= DENSITY;
                        description.height_mm /= DENSITY;
                    }
                    if core::mem::take(&mut self.is_huge) {
                        (description.width, description.height) = (HUGE, HUGE);
                    }
                    buffer[..Description::LENGTH].copy_from_slice(&description.encode());
                }
            }
            _ => {}
        }
        Ok(reply)
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.driver.disconnect(client)
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        self.driver.events()
    }

    fn signaled(&mut self, event: usize) {
        self.driver.signaled(event);
        // Il driver legge i cambiamenti prima di rispondere ad altre richieste. Se non si può segnalare, chi attendeva
        // non c'è più.
        let _ = self.changes.signal();
    }

    fn update(&mut self) -> Result<(), Error> {
        self.driver.update()
    }
}

use nova_usb::Transfer;
use nova_usb_engine::{Area, Channel, Host};
use nova_xhci::{Error, Port};

use crate::schedule::{self, Schedule};
use crate::{Controller, EhciQueue};

/// Esegue comandi e lavori con un controller EHCI.
pub type Engine = nova_usb_engine::Engine<Ehci>;

/// Byte della memoria da riservare, a un indirizzo multiplo di una pagina e sotto i 4 GiB.
pub const MEMORY: usize = nova_usb_engine::memory_length::<Ehci>();

/// Controller avviato, con i suoi elenchi.
#[derive(Clone, Copy, Debug)]
pub struct Ehci {
    controller: Controller,
    schedule: Schedule,
}

impl Ehci {
    /// Avvia il controller, appena ripristinato. `memory` è azzerata e lunga [`MEMORY`].
    pub fn start(controller: Controller, memory: Area) -> Result<Self, Error> {
        let lists = memory.memory.part(0, schedule::LENGTH);
        let Some(lists) = lists.filter(|_| memory.is_usable::<Self>()) else {
            return Err(Error::Capabilities);
        };
        let schedule = Schedule::new(lists, memory.address as u32);
        controller.start(schedule.periodic(), schedule.asynchronous());
        Ok(Self {
            controller,
            schedule,
        })
    }
}

impl Host for Ehci {
    type Queue = EhciQueue;

    const LISTS: usize = schedule::LENGTH;

    fn ports(&self) -> u8 {
        self.controller.ports()
    }

    fn port(&self, port: u8) -> Port {
        self.controller.port(port)
    }

    fn has_news(&self, port: u8) -> bool {
        self.controller.has_news(port)
    }

    fn finish_port_reset(&self, port: u8) {
        self.controller.finish_port_reset(port);
    }

    fn port_was_reset(&self, port: u8) {
        self.controller.pass_slow_device(port);
    }

    fn insert(&self, queue: &EhciQueue, transfer: Transfer, interval: u32) {
        self.schedule.insert(queue, transfer, interval);
    }

    fn remove(&self, channels: &[Option<Channel<EhciQueue>>], index: usize) {
        self.schedule.remove(channels, index);
    }

    fn release(&self) {
        self.controller.release();
    }

    fn is_released(&self) -> bool {
        self.controller.is_released()
    }

    fn acknowledge_release(&self) {
        self.controller.acknowledge_release();
    }

    /// Il controller controlla da sé tutte le code.
    fn notify(&self, _: Transfer) {}
}

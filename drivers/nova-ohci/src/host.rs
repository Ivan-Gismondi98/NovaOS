use core::sync::atomic::{Ordering, fence};

use nova_registers::Registers;
use nova_usb::Transfer;
use nova_usb_engine::{Area, Channel, Host};
use nova_xhci::{Error, Port};

use crate::queue::{SIZE, next_of, set_next_of, write_anchor};
use crate::{Controller, OhciQueue};

/// Esegue comandi e lavori con un controller OHCI.
pub type Engine = nova_usb_engine::Engine<Ohci>;

/// Byte della memoria da riservare, a un indirizzo multiplo di una pagina e sotto i 4 GiB.
pub const MEMORY: usize = nova_usb_engine::memory_length::<Ohci>();

/// Un indirizzo per ogni millisecondo, poi si ricomincia.
const FRAMES: usize = 32;
/// Elenchi periodici: ogni 1, 2, 4 e 8 millisecondi.
const LEVELS: usize = 4;
/// Poi quelli per le richieste di controllo e per i dati.
const CONTROL: usize = LEVELS;
const BULK: usize = LEVELS + 1;
const ANCHORS: usize = LEVELS + 2;
/// Memoria che il controller legge e scrive (`HCCA`), prima degli inizi degli elenchi.
const SHARED: usize = 256;
const LENGTH: usize = SHARED + ANCHORS * SIZE;

/// Controller avviato, con i suoi elenchi.
#[derive(Clone, Copy, Debug)]
pub struct Ohci {
    controller: Controller,
    lists: Registers,
    address: u32,
}

impl Ohci {
    /// Avvia il controller, appena ripristinato. `memory` è azzerata e lunga [`MEMORY`].
    pub fn start(controller: Controller, memory: Area) -> Result<Self, Error> {
        let lists = memory.memory.part(0, LENGTH);
        let Some(lists) = lists.filter(|_| memory.is_usable::<Self>()) else {
            return Err(Error::Capabilities);
        };
        let host = Self {
            controller,
            lists,
            address: memory.address as u32,
        };
        for list in 0..ANCHORS {
            // Da ogni elenco periodico si passa a quello due volte più frequente.
            let next = match list {
                1..LEVELS => host.anchor_address(list - 1),
                _ => 0,
            };
            write_anchor(&host.anchor(list), next);
        }
        for frame in 0..FRAMES {
            let level = (frame.trailing_zeros() as usize).min(LEVELS - 1);
            lists.write(4 * frame, host.anchor_address(level));
        }
        fence(Ordering::SeqCst);
        let [control, bulk] = [CONTROL, BULK].map(|list| host.anchor_address(list));
        controller.start(host.address, control, bulk);
        Ok(host)
    }

    fn anchor(&self, list: usize) -> Registers {
        let part = self.lists.part(SHARED + list * SIZE, SIZE);
        part.unwrap_or(self.lists)
    }

    fn anchor_address(&self, list: usize) -> u32 {
        self.address + (SHARED + list * SIZE) as u32
    }
}

impl Host for Ohci {
    type Queue = OhciQueue;

    const LISTS: usize = LENGTH;

    fn ports(&self) -> u8 {
        self.controller.ports()
    }

    fn port(&self, port: u8) -> Port {
        self.controller.port(port)
    }

    fn has_news(&self, port: u8) -> bool {
        self.controller.has_news(port)
    }

    /// Il controller conclude il ripristino da solo.
    fn finish_port_reset(&self, _: u8) {}

    fn insert(&self, queue: &OhciQueue, transfer: Transfer, interval: u32) {
        let anchor = self.anchor(match transfer {
            Transfer::Control => CONTROL,
            // Da microintervalli a millisecondi, che sono otto volte più lunghi.
            Transfer::Interrupt => (interval.saturating_sub(3) as usize).min(LEVELS - 1),
            _ => BULK,
        });
        queue.set_next(next_of(&anchor));
        fence(Ordering::SeqCst);
        set_next_of(&anchor, queue.address);
    }

    /// Una coda saltata conclude anche il pacchetto in corso: toglierla subito lo lascerebbe in sospeso.
    fn stop(&self, queue: &OhciQueue) -> bool {
        queue.skip();
        true
    }

    fn remove(&self, channels: &[Option<Channel<OhciQueue>>], index: usize) {
        let Some(removed) = channels.get(index).and_then(Option::as_ref) else {
            return;
        };
        let removed = &removed.queue;
        for list in 0..ANCHORS {
            let anchor = self.anchor(list);
            if next_of(&anchor) == removed.address {
                set_next_of(&anchor, removed.next());
            }
        }
        for channel in channels.iter().flatten() {
            let queue = &channel.queue;
            if queue.next() == removed.address && queue.address != removed.address {
                queue.set_next(removed.next());
            }
        }
    }

    fn release(&self) {
        self.controller.pause();
    }

    /// Il controller non avvisa, ma dopo un millisecondo ha smesso.
    fn is_released(&self) -> bool {
        true
    }

    fn acknowledge_release(&self) {
        self.controller.resume();
    }

    fn notify(&self, transfer: Transfer) {
        self.controller.notify(transfer);
    }
}

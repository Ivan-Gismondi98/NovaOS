use core::sync::atomic::{Ordering, fence};

use nova_registers::Registers;
use nova_usb::Transfer;
use nova_usb_engine::{Area, Channel, Host};
use nova_xhci::{Error, Port};

use crate::queue::{HEAD, next_of, set_next_of, write_anchor};
use crate::{Controller, Ports, UhciQueue};

/// Esegue comandi e lavori con un controller UHCI.
pub type Engine<P> = nova_usb_engine::Engine<Uhci<P>>;

/// Byte della memoria da riservare, a un indirizzo multiplo di una pagina e sotto i 4 GiB.
pub const MEMORY: usize = 2 * nova_xhci::PAGE + nova_usb_engine::MAX_CHANNELS * UhciQueue::BYTES;

/// Un indirizzo per ogni millisecondo, poi si ricomincia.
const FRAMES: usize = 1024;
/// Elenchi periodici: ogni 1, 2, 4 e 8 millisecondi.
const LEVELS: usize = 4;
/// Poi quelli per le richieste di controllo e per i dati, letti dopo quelli periodici.
const CONTROL: usize = LEVELS;
const BULK: usize = LEVELS + 1;
const ANCHORS: usize = LEVELS + 2;
/// Inizi degli elenchi, dopo gli indirizzi dei millisecondi.
const START: usize = 4 * FRAMES;
const LENGTH: usize = START + ANCHORS * HEAD;

/// Controller avviato, con i suoi elenchi.
#[derive(Clone, Copy, Debug)]
pub struct Uhci<P> {
    controller: Controller<P>,
    lists: Registers,
    address: u32,
}

impl<P: Ports + 'static> Uhci<P> {
    /// Avvia il controller, appena ripristinato. `memory` è azzerata e lunga [`MEMORY`].
    pub fn start(controller: Controller<P>, memory: Area) -> Result<Self, Error> {
        const { assert!(MEMORY >= nova_usb_engine::memory_length::<Uhci<P>>()) };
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
            // Da ogni elenco periodico si passa a quello due volte più frequente, poi agli altri.
            let next = match list {
                0 => host.anchor_address(CONTROL),
                BULK => 0,
                CONTROL => host.anchor_address(BULK),
                _ => host.anchor_address(list - 1),
            };
            write_anchor(&host.anchor(list), next);
        }
        for frame in 0..FRAMES {
            let level = (frame.trailing_zeros() as usize).min(LEVELS - 1);
            // Il secondo bit indica una coda.
            lists.write(4 * frame, host.anchor_address(level) | 2);
        }
        fence(Ordering::SeqCst);
        controller.start(host.address);
        Ok(host)
    }

    fn anchor(&self, list: usize) -> Registers {
        let part = self.lists.part(START + list * HEAD, HEAD);
        part.unwrap_or(self.lists)
    }

    fn anchor_address(&self, list: usize) -> u32 {
        self.address + (START + list * HEAD) as u32
    }
}

impl<P: Ports + 'static> Host for Uhci<P> {
    type Queue = UhciQueue;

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

    fn finish_port_reset(&self, port: u8) {
        self.controller.finish_port_reset(port);
    }

    fn port_was_reset(&self, port: u8) {
        self.controller.enable_port(port);
    }

    fn insert(&self, queue: &UhciQueue, transfer: Transfer, interval: u32) {
        let anchor = self.anchor(match transfer {
            Transfer::Control => CONTROL,
            // Da microintervalli a millisecondi, che sono otto volte più lunghi.
            Transfer::Interrupt => (interval.saturating_sub(3) as usize).min(LEVELS - 1),
            _ => BULK,
        });
        queue.set_next(next_of(&anchor));
        fence(Ordering::SeqCst);
        set_next_of(&anchor, queue.address);
        fence(Ordering::SeqCst);
    }

    fn remove(&self, channels: &[Option<Channel<UhciQueue>>], index: usize) {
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
        fence(Ordering::SeqCst);
    }

    /// Il controller rilegge gli elenchi a ogni millisecondo: basta attendere quello successivo, come fa l'esecutore.
    fn release(&self) {}

    fn is_released(&self) -> bool {
        true
    }

    fn acknowledge_release(&self) {}

    /// Anche i nuovi lavori li trova da sé.
    fn notify(&self, _: Transfer) {}
}

//! Elenchi delle code: quello circolare per controllo e dati, e quello periodico per i dispositivi che si interrogano.

use nova_registers::Registers;
use nova_usb::Transfer;

use crate::queue::{Channel, NONE, QUEUE, next_of, set_next_of, write_anchor};

/// Un indirizzo per ogni millisecondo, poi si ricomincia.
const FRAMES: usize = 1024;
/// Elenchi periodici: ogni 1, 2, 4 e 8 millisecondi.
const LEVELS: usize = 4;
/// Posto degli inizi degli elenchi, dopo quello dei millisecondi.
const ANCHORS: usize = 4 * FRAMES;
const ANCHOR: usize = 128;

/// Byte occupati dagli elenchi.
pub(crate) const LENGTH: usize = ANCHORS + (LEVELS + 1) * ANCHOR;

#[derive(Debug)]
pub(crate) struct Schedule {
    memory: Registers,
    address: u32,
}

/// Elenco a cui appartiene un canale: quello circolare è l'ultimo.
fn list_of(transfer: Transfer, interval: u32) -> usize {
    match transfer {
        // Da microintervalli a millisecondi, che sono otto volte più lunghi.
        Transfer::Interrupt => (interval.saturating_sub(3) as usize).min(LEVELS - 1),
        _ => LEVELS,
    }
}

impl Schedule {
    /// `memory` è lunga [`LENGTH`] e comincia da una pagina.
    pub(crate) fn new(memory: Registers, address: u32) -> Self {
        let created = Self { memory, address };
        for list in 0..=LEVELS {
            let next = match list {
                // Da ogni elenco periodico si passa a quello due volte più frequente.
                0 => NONE,
                LEVELS => created.anchor_address(LEVELS) | QUEUE,
                _ => created.anchor_address(list - 1) | QUEUE,
            };
            write_anchor(&created.anchor(list), next, list != LEVELS);
        }
        for frame in 0..FRAMES {
            let level = (frame.trailing_zeros() as usize).min(LEVELS - 1);
            memory.write(4 * frame, created.anchor_address(level) | QUEUE);
        }
        created
    }

    pub(crate) fn periodic(&self) -> u32 {
        self.address
    }

    pub(crate) fn asynchronous(&self) -> u32 {
        self.anchor_address(LEVELS)
    }

    fn anchor(&self, list: usize) -> Registers {
        let part = self.memory.part(ANCHORS + list * ANCHOR, ANCHOR);
        part.unwrap_or(self.memory)
    }

    fn anchor_address(&self, list: usize) -> u32 {
        self.address + (ANCHORS + list * ANCHOR) as u32
    }

    /// Aggiunge un canale appena creato.
    pub(crate) fn insert(&self, channel: &Channel, interval: u32) {
        let anchor = self.anchor(list_of(channel.transfer, interval));
        channel.set_next(next_of(&anchor));
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        set_next_of(&anchor, channel.address | QUEUE);
    }

    /// Toglie il canale in questa posizione. Il controller può usarlo ancora per poco.
    pub(crate) fn remove(&self, channels: &[Option<Channel>], index: usize) {
        let Some(removed) = channels.get(index).and_then(Option::as_ref) else {
            return;
        };
        let known = removed.address | QUEUE;
        for list in 0..=LEVELS {
            let anchor = self.anchor(list);
            if next_of(&anchor) == known {
                set_next_of(&anchor, removed.next());
            }
        }
        for channel in channels.iter().flatten() {
            if channel.next() == known && channel.address != removed.address {
                channel.set_next(removed.next());
            }
        }
    }
}

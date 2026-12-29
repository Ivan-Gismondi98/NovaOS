//! File di pacchetti in memoria condivisa, con una parte che aggiunge e una che legge.

use crate::{HEADER, MAX_PACKET};

/// Pacchetti di una fila. Potenza di due, così i contatori possono ripartire da zero.
pub const SLOTS: u32 = 64;
/// Byte di un posto: lunghezza su 8 byte, poi il pacchetto.
const SLOT: usize = 2048;
const CONTENT: usize = 8;
/// Contatori delle due file, su 4 byte ciascuno e lontani tra loro, perché li scrivono processori
/// diversi.
const COUNTERS: usize = 4096;
const COUNTER_STEP: usize = 64;
/// Stato del cavo, dopo i contatori.
const LINK: usize = 4 * COUNTER_STEP;
/// Byte della memoria di una porta.
pub const PORT_LENGTH: usize = COUNTERS + 2 * SLOTS as usize * SLOT;

/// Il contenuto più lungo di un posto. Le schede con il cavo si fermano a [`MAX_PACKET`]; le radio hanno messaggi più lunghi.
pub const MAX_CONTENT: usize = SLOT - CONTENT;

const _: () = assert!(MAX_PACKET <= MAX_CONTENT && SLOTS.is_power_of_two());

/// Memoria condivisa, che l'altra parte può modificare in ogni momento.
pub trait Memory {
    /// Legge un contatore. Ciò che l'altra parte ha scritto prima di [`Self::store`] diventa visibile.
    fn load(&self, offset: usize) -> u32;
    /// Scrive un contatore, dopo tutto ciò che lo precede.
    fn store(&self, offset: usize, value: u32);
    fn read(&self, offset: usize, target: &mut [u8]);
    fn write(&self, offset: usize, source: &[u8]);
}

/// L'altra parte non rispetta il protocollo: la porta non è più utilizzabile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken;

/// Fila di una porta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ring {
    /// Dal client alla rete.
    Outgoing,
    /// Dalla rete al client.
    Incoming,
}

impl Ring {
    fn produced(self) -> usize {
        self as usize * 2 * COUNTER_STEP
    }

    fn consumed(self) -> usize {
        self.produced() + COUNTER_STEP
    }

    fn slot(self, number: u32) -> usize {
        let index = self as usize * SLOTS as usize + (number % SLOTS) as usize;
        COUNTERS + index * SLOT
    }
}

/// Stato del cavo, scritto dal driver nella memoria della porta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Link {
    pub is_connected: bool,
    /// Cambia ogni volta che il cavo si scollega o si ricollega, anche se il client non fa in tempo a
    /// vederlo scollegato.
    pub changes: u32,
}

impl Link {
    /// Numero di valori di `changes`, che poi riparte da zero.
    const CHANGES: u32 = 1 << 31;

    /// Stato dopo una modifica.
    #[must_use]
    pub fn next(self, is_connected: bool) -> Self {
        Self {
            is_connected,
            changes: (self.changes + 1) % Self::CHANGES,
        }
    }

    pub fn write(self, memory: &impl Memory) {
        memory.store(LINK, self.changes << 1 | u32::from(self.is_connected));
    }

    pub fn read(memory: &impl Memory) -> Self {
        let value = memory.load(LINK);
        Self {
            is_connected: value & 1 != 0,
            changes: value >> 1,
        }
    }
}

/// Aggiunge pacchetti a una fila. Il proprio contatore resta in memoria privata: da quella condivisa
/// si legge solo il contatore dell'altra parte, e si controlla.
#[derive(Debug)]
pub struct Producer {
    ring: Ring,
    produced: u32,
}

impl Producer {
    /// Per una fila mai usata.
    #[must_use]
    pub fn new(ring: Ring) -> Self {
        Self { ring, produced: 0 }
    }

    /// Vero se c'è posto per un pacchetto.
    pub fn has_room(&self, memory: &impl Memory) -> Result<bool, Broken> {
        let waiting = self
            .produced
            .wrapping_sub(memory.load(self.ring.consumed()));
        if waiting > SLOTS {
            return Err(Broken);
        }
        Ok(waiting < SLOTS)
    }

    /// Restituisce `false`, senza aggiungerlo, se la fila è piena.
    ///
    /// # Panics
    ///
    /// Se la lunghezza del pacchetto non è tra [`HEADER`] e [`MAX_CONTENT`].
    pub fn push(&mut self, memory: &impl Memory, packet: &[u8]) -> Result<bool, Broken> {
        assert!(
            (HEADER..=MAX_CONTENT).contains(&packet.len()),
            "lunghezza del pacchetto non valida"
        );
        if !self.has_room(memory)? {
            return Ok(false);
        }
        let slot = self.ring.slot(self.produced);
        memory.write(slot, &(packet.len() as u64).to_le_bytes());
        memory.write(slot + CONTENT, packet);
        self.produced = self.produced.wrapping_add(1);
        memory.store(self.ring.produced(), self.produced);
        Ok(true)
    }
}

/// Legge i pacchetti di una fila, con le stesse cautele di [`Producer`].
#[derive(Debug)]
pub struct Consumer {
    ring: Ring,
    consumed: u32,
}

impl Consumer {
    /// Per una fila mai usata.
    #[must_use]
    pub fn new(ring: Ring) -> Self {
        Self { ring, consumed: 0 }
    }

    /// Copia il prossimo pacchetto e ne restituisce la lunghezza, o `None` se non ce ne sono. Uno che non entra in
    /// `target` è un errore dell'altra parte.
    pub fn pop<const LENGTH: usize>(
        &mut self,
        memory: &impl Memory,
        target: &mut [u8; LENGTH],
    ) -> Result<Option<usize>, Broken> {
        let waiting = memory
            .load(self.ring.produced())
            .wrapping_sub(self.consumed);
        if waiting > SLOTS {
            return Err(Broken);
        }
        if waiting == 0 {
            return Ok(None);
        }
        let slot = self.ring.slot(self.consumed);
        let mut length = [0; CONTENT];
        memory.read(slot, &mut length);
        let length = usize::try_from(u64::from_le_bytes(length))
            .ok()
            .filter(|length| (HEADER..=LENGTH.min(MAX_CONTENT)).contains(length))
            .ok_or(Broken)?;
        memory.read(slot + CONTENT, &mut target[..length]);
        self.consumed = self.consumed.wrapping_add(1);
        memory.store(self.ring.consumed(), self.consumed);
        Ok(Some(length))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use core::cell::RefCell;
    use std::vec;
    use std::vec::Vec;

    use super::*;
    use crate::MAX_PAYLOAD;

    struct Shared(RefCell<Vec<u8>>);

    impl Shared {
        fn new() -> Self {
            Self(RefCell::new(vec![0; PORT_LENGTH]))
        }
    }

    impl Memory for Shared {
        fn load(&self, offset: usize) -> u32 {
            let mut value = [0; 4];
            self.read(offset, &mut value);
            u32::from_le_bytes(value)
        }

        fn store(&self, offset: usize, value: u32) {
            self.write(offset, &value.to_le_bytes());
        }

        fn read(&self, offset: usize, target: &mut [u8]) {
            target.copy_from_slice(&self.0.borrow()[offset..offset + target.len()]);
        }

        fn write(&self, offset: usize, source: &[u8]) {
            self.0.borrow_mut()[offset..offset + source.len()].copy_from_slice(source);
        }
    }

    fn packet(number: usize) -> Vec<u8> {
        let length = HEADER + number * 97 % (MAX_PAYLOAD + 1);
        (0..length)
            .map(|index| (index * 7 + number) as u8)
            .collect()
    }

    #[test]
    fn packets_arrive_in_order_in_both_directions() {
        let memory = Shared::new();
        let rings = [Ring::Outgoing, Ring::Incoming];
        // I contatori superano il valore massimo durante la prova.
        let start = u32::MAX - 100;
        let mut producers = rings.map(|ring| Producer {
            ring,
            produced: start,
        });
        let mut consumers = rings.map(|ring| Consumer {
            ring,
            consumed: start,
        });
        for ring in rings {
            memory.store(ring.produced(), start);
            memory.store(ring.consumed(), start);
        }
        let mut target = [0; MAX_PACKET];
        for round in 0..40 {
            for (side, producer) in producers.iter_mut().enumerate() {
                for number in 0..SLOTS as usize {
                    let packet = packet(round * 131 + side * 17 + number);
                    assert_eq!(producer.push(&memory, &packet), Ok(true));
                }
                assert_eq!(producer.push(&memory, &packet(0)), Ok(false));
            }
            for (side, consumer) in consumers.iter_mut().enumerate() {
                for number in 0..SLOTS as usize {
                    let expected = packet(round * 131 + side * 17 + number);
                    let length = consumer.pop(&memory, &mut target).unwrap().unwrap();
                    assert_eq!(target[..length], expected);
                }
                assert_eq!(consumer.pop(&memory, &mut target), Ok(None));
            }
        }
    }

    #[test]
    fn wrong_counters_and_lengths_are_refused() {
        let ring = Ring::Outgoing;
        let mut target = [0; MAX_PACKET];
        for produced in [SLOTS + 1, u32::MAX] {
            let memory = Shared::new();
            memory.store(ring.produced(), produced);
            let popped = Consumer::new(ring).pop(&memory, &mut target);
            assert_eq!(popped, Err(Broken));
        }
        let memory = Shared::new();
        memory.store(ring.consumed(), 1);
        assert_eq!(Producer::new(ring).push(&memory, &packet(1)), Err(Broken));
        for length in [0, HEADER as u64 - 1, MAX_PACKET as u64 + 1, u64::MAX] {
            let memory = Shared::new();
            memory.write(ring.slot(0), &length.to_le_bytes());
            memory.store(ring.produced(), 1);
            let popped = Consumer::new(ring).pop(&memory, &mut target);
            assert_eq!(popped, Err(Broken));
        }
    }

    #[test]
    fn slots_fill_the_memory_without_overlapping() {
        assert_eq!(Ring::Outgoing.slot(0), COUNTERS);
        assert_eq!(Ring::Outgoing.slot(SLOTS), COUNTERS);
        assert_eq!(
            Ring::Incoming.slot(0),
            Ring::Outgoing.slot(SLOTS - 1) + SLOT
        );
        assert_eq!(Ring::Incoming.slot(SLOTS - 1) + SLOT, PORT_LENGTH);
        assert!(Ring::Incoming.consumed() + 4 <= COUNTERS);
    }
}

//! Fila di periodi in memoria condivisa, con una parte che aggiunge e una che legge.

use crate::PERIOD_LENGTH;

/// Periodi di una fila: 160 millisecondi. Potenza di due, così i contatori possono ripartire da zero.
pub const SLOTS: u32 = 32;
/// Byte di un posto.
const SLOT: usize = 1024;
/// Contatori, su 4 byte ciascuno e lontani tra loro, perché li scrivono processori diversi.
const COUNTERS: usize = 4096;
const PRODUCED: usize = 0;
const CONSUMED: usize = 64;
/// Byte della memoria di una porta.
pub const PORT_LENGTH: usize = COUNTERS + SLOTS as usize * SLOT;

const _: () = assert!(PERIOD_LENGTH <= SLOT && SLOTS.is_power_of_two());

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

fn slot(number: u32) -> usize {
    COUNTERS + (number % SLOTS) as usize * SLOT
}

/// Aggiunge periodi alla fila. Il proprio contatore resta in memoria privata: da quella condivisa si
/// legge solo il contatore dell'altra parte, e si controlla.
#[derive(Debug, Default)]
pub struct Producer {
    produced: u32,
}

impl Producer {
    /// Periodi aggiunti e non ancora conclusi: per chi riproduce, quelli che devono ancora suonare.
    pub fn waiting(&self, memory: &impl Memory) -> Result<u32, Broken> {
        let waiting = self.produced.wrapping_sub(memory.load(CONSUMED));
        if waiting > SLOTS {
            return Err(Broken);
        }
        Ok(waiting)
    }

    /// Restituisce `false`, senza aggiungerlo, se la fila è piena.
    pub fn push(
        &mut self,
        memory: &impl Memory,
        data: &[u8; PERIOD_LENGTH],
    ) -> Result<bool, Broken> {
        if self.waiting(memory)? == SLOTS {
            return Ok(false);
        }
        memory.write(slot(self.produced), data);
        self.produced = self.produced.wrapping_add(1);
        memory.store(PRODUCED, self.produced);
        Ok(true)
    }
}

/// Legge i periodi di una fila, con le stesse cautele di [`Producer`].
///
/// Un periodo si legge con [`Self::take`] e si conclude con [`Self::finish`]: tra i due momenti il suo
/// posto resta occupato. Chi riproduce lo conclude solo quando la scheda lo ha suonato.
#[derive(Debug, Default)]
pub struct Consumer {
    taken: u32,
    finished: u32,
}

impl Consumer {
    /// Periodi che si possono leggere.
    pub fn waiting(&self, memory: &impl Memory) -> Result<u32, Broken> {
        let held = self.taken.wrapping_sub(self.finished);
        let waiting = memory.load(PRODUCED).wrapping_sub(self.taken);
        if waiting > SLOTS - held {
            return Err(Broken);
        }
        Ok(waiting)
    }

    /// Copia il prossimo periodo. Restituisce `false` se non ce ne sono.
    pub fn take(
        &mut self,
        memory: &impl Memory,
        target: &mut [u8; PERIOD_LENGTH],
    ) -> Result<bool, Broken> {
        if self.waiting(memory)? == 0 {
            return Ok(false);
        }
        memory.read(slot(self.taken), target);
        self.taken = self.taken.wrapping_add(1);
        Ok(true)
    }

    /// Conclude il periodo letto da più tempo.
    ///
    /// # Panics
    ///
    /// Se tutti i periodi letti sono già conclusi.
    pub fn finish(&mut self, memory: &impl Memory) {
        assert!(self.finished != self.taken, "nessun periodo da concludere");
        self.finished = self.finished.wrapping_add(1);
        memory.store(CONSUMED, self.finished);
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use core::cell::RefCell;
    use std::vec;
    use std::vec::Vec;

    use super::*;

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

    fn period(number: u32) -> [u8; PERIOD_LENGTH] {
        core::array::from_fn(|index| (index as u32 * 7 + number * 13) as u8)
    }

    #[test]
    fn periods_arrive_in_order_and_hold_their_place_until_finished() {
        let memory = Shared::new();
        // I contatori superano il valore massimo durante la prova.
        let start = u32::MAX - 100;
        let mut producer = Producer { produced: start };
        let mut consumer = Consumer {
            taken: start,
            finished: start,
        };
        memory.store(PRODUCED, start);
        memory.store(CONSUMED, start);
        let mut target = [0; PERIOD_LENGTH];
        for round in 0..20 {
            for number in 0..SLOTS {
                let data = period(round * SLOTS + number);
                assert_eq!(producer.push(&memory, &data), Ok(true));
            }
            assert_eq!(producer.push(&memory, &period(0)), Ok(false));
            for number in 0..SLOTS {
                assert_eq!(consumer.take(&memory, &mut target), Ok(true));
                assert_eq!(target, period(round * SLOTS + number));
            }
            assert_eq!(consumer.take(&memory, &mut target), Ok(false));
            // Letti ma non conclusi: la fila è ancora piena.
            assert_eq!(producer.push(&memory, &period(0)), Ok(false));
            for number in 0..SLOTS {
                assert_eq!(producer.waiting(&memory), Ok(SLOTS - number));
                consumer.finish(&memory);
            }
            assert_eq!(producer.waiting(&memory), Ok(0));
        }
    }

    #[test]
    fn wrong_counters_are_refused() {
        let mut target = [0; PERIOD_LENGTH];
        for produced in [SLOTS + 1, u32::MAX] {
            let memory = Shared::new();
            memory.store(PRODUCED, produced);
            assert_eq!(Consumer::default().take(&memory, &mut target), Err(Broken));
        }
        // Più periodi del possibile, contando quelli non conclusi.
        let memory = Shared::new();
        let mut consumer = Consumer::default();
        memory.store(PRODUCED, SLOTS);
        assert_eq!(consumer.take(&memory, &mut target), Ok(true));
        memory.store(PRODUCED, SLOTS + 1);
        assert_eq!(consumer.take(&memory, &mut target), Err(Broken));

        let memory = Shared::new();
        memory.store(CONSUMED, 1);
        let mut producer = Producer::default();
        assert_eq!(producer.waiting(&memory), Err(Broken));
        assert_eq!(producer.push(&memory, &period(1)), Err(Broken));
    }

    #[test]
    fn slots_fill_the_memory_without_overlapping() {
        assert_eq!(slot(0), COUNTERS);
        assert_eq!(slot(SLOTS), COUNTERS);
        assert_eq!(slot(SLOTS - 1) + SLOT, PORT_LENGTH);
    }
}

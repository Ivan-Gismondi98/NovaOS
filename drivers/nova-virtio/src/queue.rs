use core::sync::atomic::{Ordering, fence};

use crate::{Error, Registers};

/// Posti di una coda al massimo. Tutta la coda sta in una pagina.
pub const MAX_QUEUE_SIZE: u16 = 64;
/// Memoria necessaria a una coda.
pub const QUEUE_BYTES: usize = 4096;

const DESCRIPTOR_SIZE: usize = 16;
const HAS_NEXT: u16 = 1;
const WRITABLE: u16 = 2;
/// Indica la fine di un elenco di posti.
const NONE: u8 = u8::MAX;

/// Memoria da far leggere o scrivere al dispositivo.
#[derive(Clone, Copy, Debug)]
pub struct Buffer {
    /// Indirizzo per il dispositivo.
    pub address: u64,
    pub length: u32,
    /// Il dispositivo scrive invece di leggere.
    pub writable: bool,
}

/// Richiesta conclusa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completed {
    /// Valore restituito da [`Queue::submit`].
    pub token: u16,
    /// Byte scritti dal dispositivo.
    pub length: u32,
}

/// Coda di richieste.
///
/// Il dispositivo può alterare tutta la memoria condivisa: ciò che serve a ritrovare le richieste
/// resta in memoria privata.
pub struct Queue {
    memory: Registers,
    address: u64,
    size: u16,
    /// Posto successivo della stessa richiesta o dell'elenco dei posti liberi.
    next: [u8; MAX_QUEUE_SIZE as usize],
    /// Byte che il dispositivo può scrivere, per il primo posto di ogni richiesta in corso.
    pending: [Option<u32>; MAX_QUEUE_SIZE as usize],
    first_free: u8,
    free: u16,
    in_flight: u16,
    submitted: u16,
    completed: u16,
}

impl Queue {
    /// `memory` è lunga almeno [`QUEUE_BYTES`] e azzerata; il dispositivo la vede all'indirizzo
    /// `address`. `size` è una potenza di due, al massimo [`MAX_QUEUE_SIZE`].
    ///
    /// # Panics
    ///
    /// Se gli argomenti non rispettano questi limiti.
    #[must_use]
    pub fn new(memory: Registers, address: u64, size: u16) -> Self {
        assert!(
            size.is_power_of_two() && size <= MAX_QUEUE_SIZE,
            "dimensione della coda non valida"
        );
        assert!(
            memory.length() >= QUEUE_BYTES && address.is_multiple_of(16),
            "memoria della coda non adatta"
        );
        let mut next = [NONE; MAX_QUEUE_SIZE as usize];
        for (index, next) in (1..size as u8).zip(&mut next) {
            *next = index;
        }
        Self {
            memory,
            address,
            size,
            next,
            pending: [None; MAX_QUEUE_SIZE as usize],
            first_free: 0,
            free: size,
            in_flight: 0,
            submitted: 0,
            completed: 0,
        }
    }

    #[must_use]
    pub fn size(&self) -> u16 {
        self.size
    }

    fn available(&self) -> usize {
        DESCRIPTOR_SIZE * usize::from(self.size)
    }

    fn used(&self) -> usize {
        (self.available() + 4 + 2 * usize::from(self.size)).next_multiple_of(4)
    }

    /// Indirizzi, per il dispositivo, di descrizioni, richieste e risposte.
    #[must_use]
    pub fn addresses(&self) -> [u64; 3] {
        [0, self.available(), self.used()].map(|offset| self.address + offset as u64)
    }

    /// Aggiunge una richiesta. `None` se mancano posti o se `buffers` è vuoto. Il dispositivo la
    /// legge dopo un avviso di [`crate::Notifier`].
    ///
    /// # Safety
    ///
    /// Fino alla risposta la memoria deve restare del dispositivo: nessun riferimento Rust può
    /// indicarla.
    pub unsafe fn submit(&mut self, buffers: &[Buffer]) -> Option<u16> {
        if buffers.is_empty() || buffers.len() > usize::from(self.free) {
            return None;
        }
        let head = self.first_free;
        let mut slot = head;
        let mut writable = 0_u32;
        for (index, buffer) in buffers.iter().enumerate() {
            let next = self.next[usize::from(slot)];
            let last = index + 1 == buffers.len();
            let mut flags = if last { 0 } else { HAS_NEXT };
            if buffer.writable {
                flags |= WRITABLE;
                writable = writable.saturating_add(buffer.length);
            }
            let offset = usize::from(slot) * DESCRIPTOR_SIZE;
            self.memory.write_u64(offset, buffer.address);
            self.memory.write(offset + 8, buffer.length);
            self.memory.write(offset + 12, flags);
            let next_index = if last { 0 } else { u16::from(next) };
            self.memory.write(offset + 14, next_index);
            if last {
                self.next[usize::from(slot)] = NONE;
                self.first_free = next;
            }
            slot = next;
        }
        self.free -= buffers.len() as u16;
        self.in_flight += 1;
        self.pending[usize::from(head)] = Some(writable);

        let position = usize::from(self.submitted % self.size);
        let token = u16::from(head);
        self.memory
            .write(self.available() + 4 + 2 * position, token);
        // Il dispositivo deve vedere la richiesta completa prima del nuovo contatore.
        fence(Ordering::Release);
        self.submitted = self.submitted.wrapping_add(1);
        self.memory.write(self.available() + 2, self.submitted);
        Some(token)
    }

    /// Restituisce una richiesta conclusa. Dopo un errore la coda non è più utilizzabile finché il
    /// dispositivo non viene ripristinato.
    pub fn complete(&mut self) -> Result<Option<Completed>, Error> {
        let total: u16 = self.memory.read(self.used() + 2);
        let ready = total.wrapping_sub(self.completed);
        if ready == 0 {
            return Ok(None);
        }
        if ready > self.in_flight {
            return Err(Error::Response);
        }
        // La risposta va letta dopo il contatore che la annuncia.
        fence(Ordering::Acquire);
        let position = usize::from(self.completed % self.size);
        let offset = self.used() + 4 + 8 * position;
        let token: u32 = self.memory.read(offset);
        let length: u32 = self.memory.read(offset + 4);
        let head = usize::try_from(token).unwrap_or(usize::MAX);
        let writable = self
            .pending
            .get_mut(head)
            .and_then(Option::take)
            .ok_or(Error::Response)?;
        if length > writable {
            return Err(Error::Response);
        }

        // Restituisce tutti i posti della richiesta all'elenco di quelli liberi.
        let mut last = head;
        self.free += 1;
        while self.next[last] != NONE {
            last = usize::from(self.next[last]);
            self.free += 1;
        }
        self.next[last] = self.first_free;
        self.first_free = head as u8;
        self.in_flight -= 1;
        self.completed = self.completed.wrapping_add(1);
        Ok(Some(Completed {
            token: head as u16,
            length,
        }))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use core::ptr::NonNull;
    use std::boxed::Box;
    use std::vec::Vec;

    use super::*;

    #[repr(align(4096))]
    struct Page([u8; QUEUE_BYTES]);

    /// Coda con il suo dispositivo simulato, che legge e scrive la stessa memoria.
    struct Simulation {
        memory: Registers,
        queue: Queue,
        seen: u16,
        answered: u16,
    }

    const BASE: u64 = 0x10_0000;
    const SIZE: u16 = 8;

    impl Simulation {
        fn new() -> Self {
            let page = Box::leak(Box::new(Page([0; QUEUE_BYTES])));
            let start = NonNull::from(&mut page.0).cast();
            // SAFETY: la pagina non viene mai liberata e nessun altro la usa.
            let memory = unsafe { Registers::new(start, QUEUE_BYTES) };
            Self {
                memory,
                queue: Queue::new(memory, BASE, SIZE),
                seen: 0,
                answered: 0,
            }
        }

        fn submit(&mut self, lengths: &[(u32, bool)]) -> Option<u16> {
            let buffers: Vec<_> = lengths
                .iter()
                .map(|(length, writable)| Buffer {
                    address: 0x5000 + u64::from(*length),
                    length: *length,
                    writable: *writable,
                })
                .collect();
            // SAFETY: il dispositivo simulato non usa quella memoria.
            unsafe { self.queue.submit(&buffers) }
        }

        fn offsets(&self) -> [usize; 3] {
            self.queue
                .addresses()
                .map(|address| (address - BASE) as usize)
        }

        /// Legge la prossima richiesta: primo posto e lunghezze.
        fn take(&mut self) -> Option<(u16, Vec<u32>)> {
            let [_, available, _] = self.offsets();
            if self.memory.read::<u16>(available + 2) == self.seen {
                return None;
            }
            let position = usize::from(self.seen % SIZE);
            let head: u16 = self.memory.read(available + 4 + 2 * position);
            self.seen = self.seen.wrapping_add(1);
            let mut lengths = Vec::new();
            let mut slot = usize::from(head);
            loop {
                let offset = slot * DESCRIPTOR_SIZE;
                lengths.push(self.memory.read(offset + 8));
                if self.memory.read::<u16>(offset + 12) & HAS_NEXT == 0 {
                    return Some((head, lengths));
                }
                slot = usize::from(self.memory.read::<u16>(offset + 14));
            }
        }

        fn answer(&mut self, token: u32, length: u32) {
            let [_, _, used] = self.offsets();
            let position = usize::from(self.answered % SIZE);
            self.memory.write(used + 4 + 8 * position, token);
            self.memory.write(used + 8 + 8 * position, length);
            self.answered = self.answered.wrapping_add(1);
            self.memory.write(used + 2, self.answered);
        }
    }

    #[test]
    fn requests_reach_the_device_and_come_back_in_any_order() {
        let mut test = Simulation::new();
        // Abbastanza giri da far ricominciare i contatori a 16 bit.
        for round in 0..30_000_u32 {
            let first = test.submit(&[(16, false), (512, true), (1, true)]).unwrap();
            let second = test.submit(&[(round, true)]).unwrap();
            assert_eq!(test.take(), Some((first, [16, 512, 1].into())));
            assert_eq!(test.take(), Some((second, [round].into())));
            assert_eq!(test.take(), None);
            assert_eq!(test.queue.complete(), Ok(None));
            test.answer(second.into(), round);
            test.answer(first.into(), 513);
            for (token, length) in [(second, round), (first, 513)] {
                let expected = Completed { token, length };
                assert_eq!(test.queue.complete(), Ok(Some(expected)));
            }
            assert_eq!(test.queue.complete(), Ok(None));
        }
    }

    #[test]
    fn full_queue_refuses_requests() {
        let mut test = Simulation::new();
        assert_eq!(test.submit(&[]), None);
        assert_eq!(test.submit(&[(1, true); 9]), None);
        let tokens: Vec<_> = (0..4)
            .map(|_| test.submit(&[(1, true); 2]).unwrap())
            .collect();
        assert_eq!(test.submit(&[(1, true)]), None);
        test.answer(tokens[2].into(), 2);
        assert!(test.queue.complete().unwrap().is_some());
        assert_eq!(test.submit(&[(1, true); 3]), None);
        assert!(test.submit(&[(1, true); 2]).is_some());
    }

    #[test]
    fn inconsistent_answers_are_refused() {
        // Richiesta inesistente, posto non iniziale, troppi byte.
        for (token, length) in [(8, 0), (u32::MAX, 0), (5, 0), (1, 0), (0, 3)] {
            let mut test = Simulation::new();
            assert_eq!(test.submit(&[(9, false), (2, true)]), Some(0));
            test.answer(token, length);
            assert_eq!(test.queue.complete(), Err(Error::Response), "{token}");
        }
        // Più risposte delle richieste.
        let mut test = Simulation::new();
        assert_eq!(test.submit(&[(2, true)]), Some(0));
        test.answer(0, 2);
        test.answer(0, 2);
        assert_eq!(test.queue.complete(), Err(Error::Response));
    }
}

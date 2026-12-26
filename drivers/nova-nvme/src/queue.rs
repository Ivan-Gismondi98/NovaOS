use core::sync::atomic::{Ordering, fence};

use nova_registers::Registers;

use crate::{Command, Controller, Error, PAGE};

/// Posti di una coda. Le richieste, da 64 byte, occupano una pagina intera.
pub const ENTRIES: u16 = 64;
const SUBMISSION: usize = 64;
const COMPLETION: usize = 16;

/// Esito di una richiesta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completion {
    /// Tipo e codice dell'errore; zero se la richiesta è riuscita.
    pub status: u16,
}

/// Coda delle richieste e coda delle risposte, usate per una richiesta alla volta.
#[derive(Debug)]
pub struct Queue {
    submissions: Registers,
    completions: Registers,
    registers: Registers,
    doorbells: [usize; 2],
    number: u16,
    /// Prossimo posto di ciascuna coda.
    next: [u16; 2],
    /// Valore che distingue una risposta nuova da quelle del giro precedente.
    phase: u16,
    /// Numero della richiesta in corso, se `is_busy`, o della prossima.
    request: u16,
    is_busy: bool,
}

impl Queue {
    /// `submissions` e `completions` sono due pagine azzerate, dello stesso indirizzo comunicato al disco.
    ///
    /// # Panics
    ///
    /// Se la memoria è più corta di una pagina.
    #[must_use]
    pub fn new(
        controller: &Controller,
        number: u16,
        submissions: Registers,
        completions: Registers,
    ) -> Self {
        assert!(submissions.length() >= PAGE && completions.length() >= PAGE);
        Self {
            submissions,
            completions,
            registers: controller.registers(),
            doorbells: controller.doorbells(number),
            number,
            next: [0; 2],
            phase: 1,
            request: 0,
            is_busy: false,
        }
    }

    /// Invia una richiesta. Restituisce falso, senza inviarla, se la precedente è ancora in corso.
    ///
    /// # Safety
    ///
    /// Fino alla risposta la memoria indicata dalla richiesta deve restare del disco: nessun riferimento Rust può
    /// indicarla.
    #[must_use]
    pub unsafe fn submit(&mut self, command: &Command) -> bool {
        if self.is_busy {
            return false;
        }
        self.is_busy = true;
        let start = usize::from(self.next[0]) * SUBMISSION;
        for (index, word) in command.encode(self.request).iter().enumerate() {
            self.submissions.write(start + 4 * index, *word);
        }
        self.next[0] = (self.next[0] + 1) % ENTRIES;
        // Il disco deve vedere la richiesta completa prima dell'avviso.
        fence(Ordering::SeqCst);
        self.registers
            .write(self.doorbells[0], u32::from(self.next[0]));
        true
    }

    /// Restituisce la risposta, se è arrivata. Dopo un errore il disco va ripristinato.
    pub fn complete(&mut self) -> Result<Option<Completion>, Error> {
        let start = usize::from(self.next[1]) * COMPLETION;
        let status: u16 = self.completions.read(start + 14);
        if status & 1 != self.phase {
            return Ok(None);
        }
        // Il resto della risposta va letto dopo il valore che la annuncia.
        fence(Ordering::Acquire);
        let queue: u16 = self.completions.read(start + 10);
        let request: u16 = self.completions.read(start + 12);
        if !self.is_busy || (queue, request) != (self.number, self.request) {
            return Err(Error::Response);
        }
        self.is_busy = false;
        self.request = self.request.wrapping_add(1);
        self.next[1] = (self.next[1] + 1) % ENTRIES;
        if self.next[1] == 0 {
            self.phase ^= 1;
        }
        self.registers
            .write(self.doorbells[1], u32::from(self.next[1]));
        // Codice in 8 bit e tipo in 3. Gli altri indicano solo se conviene riprovare.
        let status = status >> 1 & 0x7ff;
        Ok(Some(Completion { status }))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    extern crate std;
    use core::ptr::NonNull;
    use std::vec;

    use super::*;

    /// Memoria azzerata, allineata a una pagina.
    pub(crate) fn memory(length: usize) -> Registers {
        #[repr(align(4096))]
        #[derive(Clone)]
        struct Page([u8; PAGE]);

        assert!(length.is_multiple_of(PAGE));
        let pages = vec![Page([0; PAGE]); length / PAGE].leak();
        assert!(pages.iter().all(|page| page.0[0] == 0));
        // SAFETY: la memoria non viene mai liberata e nessun altro la usa.
        unsafe { Registers::new(NonNull::from(pages).cast(), length) }
    }

    /// Coda numero 1 con il suo disco simulato.
    struct Simulation {
        registers: Registers,
        submissions: Registers,
        completions: Registers,
        queue: Queue,
        answered: usize,
    }

    impl Simulation {
        fn new() -> Self {
            let registers = memory(0x2000);
            registers.write_u64(0, 1 << 37 | 63);
            let controller = Controller::new(registers).unwrap();
            let [submissions, completions] = [(); 2].map(|()| memory(PAGE));
            Self {
                registers,
                submissions,
                completions,
                queue: Queue::new(&controller, 1, submissions, completions),
                answered: 0,
            }
        }

        fn submit(&mut self, namespace: u32) -> bool {
            // SAFETY: la richiesta non indica memoria.
            unsafe { self.queue.submit(&Command::flush(namespace)) }
        }

        fn answer(&mut self, queue: u16, request: u16, status: u16) {
            let start = self.answered % 64 * COMPLETION;
            let phase = 1 - (self.answered / 64 % 2) as u16;
            self.completions.write(start + 10, queue);
            self.completions.write(start + 12, request);
            self.completions.write(start + 14, status << 1 | phase);
            self.answered += 1;
        }
    }

    #[test]
    fn requests_and_answers_go_around_the_queues() {
        let mut test = Simulation::new();
        // Abbastanza da far ricominciare anche il numero delle richieste.
        for round in 0..70_000_u32 {
            let place = round as usize % 64;
            assert!(test.submit(round));
            assert!(!test.submit(round), "coda occupata");
            assert_eq!(
                test.registers.read::<u32>(0x1008) as usize,
                (place + 1) % 64
            );
            let start = place * SUBMISSION;
            assert_eq!(test.submissions.read::<u16>(start + 2), round as u16);
            assert_eq!(test.submissions.read::<u32>(start + 4), round);

            assert_eq!(test.queue.complete(), Ok(None));
            let status = (round % 0x800) as u16;
            // I bit alti non fanno parte dell'errore.
            test.answer(1, round as u16, status | 0x4000);
            assert_eq!(test.queue.complete(), Ok(Some(Completion { status })));
            assert_eq!(
                test.registers.read::<u32>(0x100c) as usize,
                (place + 1) % 64
            );
            assert_eq!(test.queue.complete(), Ok(None));
        }
    }

    #[test]
    fn inconsistent_answers_are_refused() {
        for (queue, request) in [(0, 0), (1, 1), (2, 0), (1, u16::MAX)] {
            let mut test = Simulation::new();
            assert!(test.submit(1));
            test.answer(queue, request, 0);
            assert_eq!(test.queue.complete(), Err(Error::Response));
        }
        // Una risposta senza richiesta.
        let mut test = Simulation::new();
        test.answer(1, 0, 0);
        assert_eq!(test.queue.complete(), Err(Error::Response));
    }
}

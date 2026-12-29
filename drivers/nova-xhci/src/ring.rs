use core::sync::atomic::{Ordering, fence};

use nova_registers::Registers;

use crate::{Event, Work};

/// Byte di ogni elemento.
const SIZE: usize = 16;

/// Coda di lavori per il controller. Occupa memoria circolare: l'ultimo elemento rimanda al primo.
#[derive(Debug)]
pub struct Ring {
    memory: Registers,
    address: u64,
    /// Prossimo elemento da scrivere.
    next: usize,
    /// Valore che distingue gli elementi nuovi da quelli del giro precedente.
    cycle: u32,
}

impl Ring {
    /// Prepara una coda vuota. `address` è l'indirizzo della memoria per il controller, multiplo di 64.
    ///
    /// # Panics
    ///
    /// Se la memoria non contiene almeno due elementi.
    #[must_use]
    pub fn new(memory: Registers, address: u64) -> Self {
        assert!(memory.length() >= 2 * SIZE && address.is_multiple_of(64));
        for word in 0..memory.length() / 4 {
            memory.write(4 * word, 0_u32);
        }
        Self {
            memory,
            address,
            next: 0,
            cycle: 1,
        }
    }

    /// Indirizzo da comunicare al controller, valido finché la coda è vuota e nuova.
    #[must_use]
    pub fn address(&self) -> u64 {
        self.address
    }

    /// Posto del prossimo lavoro, da cui il controller può riprendere: vedere [`crate::Command::Skip`].
    #[must_use]
    pub fn position(&self) -> u64 {
        (self.address + (self.next * SIZE) as u64) | u64::from(self.cycle)
    }

    /// Aggiunge un lavoro e ne restituisce l'indirizzo, che identifica l'avviso della sua fine. Il
    /// controller lo può eseguire anche prima dell'avviso di [`crate::Controller::notify`].
    ///
    /// # Safety
    ///
    /// - Fino alla fine del lavoro la memoria che indica deve restare del controller: nessun riferimento Rust può
    ///   indicarla.
    /// - I lavori non ancora conclusi devono essere meno degli elementi della coda, esclusi due.
    pub unsafe fn push(&mut self, work: Work) -> u64 {
        let position = self.next;
        self.write(position, work);
        self.next += 1;
        let last = self.memory.length() / SIZE - 1;
        if self.next == last {
            self.write(last, Work::link(self.address));
            (self.next, self.cycle) = (0, self.cycle ^ 1);
        }
        self.address + (position * SIZE) as u64
    }

    /// Quanti lavori fa è stato aggiunto quello indicato dall'avviso: 1 è l'ultimo. Un indirizzo estraneo alla coda non ha
    /// risposta. Vale per i lavori non ancora conclusi, perché i posti si riusano.
    #[must_use]
    pub fn age(&self, work: u64) -> Option<usize> {
        let last = self.memory.length() / SIZE - 1;
        let offset = usize::try_from(work.checked_sub(self.address)?).ok()?;
        let position = offset / SIZE;
        (offset.is_multiple_of(SIZE) && position < last)
            .then(|| (self.next + last - position - 1) % last + 1)
    }

    fn write(&self, position: usize, work: Work) {
        let start = position * SIZE;
        self.memory.write_u64(start, work.parameter);
        self.memory.write(start + 8, work.status);
        // Il controller deve vedere il resto prima del valore che lo rende valido.
        fence(Ordering::SeqCst);
        self.memory.write(start + 12, work.control | self.cycle);
    }
}

/// Legge i lavori di una [`Ring`] al posto del controller. Serve a chi ne realizza uno con un programma, per esempio per
/// controller di un tipo precedente.
#[derive(Clone, Copy, Debug)]
pub struct Reader {
    memory: Registers,
    address: u64,
    next: usize,
    cycle: u32,
}

impl Reader {
    /// `address` è quello della coda, ancora nuova, con cui comincia `memory`. Il resto della memoria può essere di altri:
    /// la fine della coda si riconosce dal rimando.
    #[must_use]
    pub fn new(memory: Registers, address: u64) -> Self {
        Self {
            memory,
            address,
            next: 0,
            cycle: 1,
        }
    }

    /// Posto del prossimo lavoro, come [`Ring::position`].
    #[must_use]
    pub fn position(&self) -> u64 {
        (self.address + (self.next * SIZE) as u64) | u64::from(self.cycle)
    }

    /// Riprende da [`Ring::position`]. Falso se il posto non appartiene alla coda.
    #[must_use]
    pub fn move_to(&mut self, position: u64) -> bool {
        let offset = (position & !0xf).checked_sub(self.address);
        let index = offset.map(|offset| offset as usize / SIZE);
        let Some(index) = index.filter(|index| *index < self.memory.length() / SIZE) else {
            return false;
        };
        (self.next, self.cycle) = (index, position as u32 & 1);
        true
    }
}

impl Iterator for Reader {
    type Item = (u64, Work);

    /// Il prossimo lavoro e il suo indirizzo, se è già stato aggiunto.
    fn next(&mut self) -> Option<Self::Item> {
        // Al massimo un rimando, poi un lavoro.
        for _ in 0..2 {
            let start = self.next * SIZE;
            if start + SIZE > self.memory.length() {
                return None;
            }
            let control: u32 = self.memory.read(start + 12);
            if control & 1 != self.cycle {
                return None;
            }
            fence(Ordering::Acquire);
            if Work::is_link(control) {
                (self.next, self.cycle) = (0, self.cycle ^ 1);
                continue;
            }
            self.next += 1;
            let work = Work {
                parameter: self.memory.read_u64(start),
                status: self.memory.read(start + 8),
                control: control & !1,
            };
            return Some((self.address + start as u64, work));
        }
        None
    }
}

/// Coda degli avvisi del controller.
#[derive(Debug)]
pub struct EventRing {
    memory: Registers,
    address: u64,
    next: usize,
    cycle: u32,
}

impl EventRing {
    /// `memory` è azzerata, e `address` è il suo indirizzo per il controller.
    #[must_use]
    pub fn new(memory: Registers, address: u64) -> Self {
        Self {
            memory,
            address,
            next: 0,
            cycle: 1,
        }
    }

    pub(crate) fn address(&self) -> u64 {
        self.address
    }

    /// Elementi della coda.
    pub(crate) fn length(&self) -> u32 {
        (self.memory.length() / SIZE) as u32
    }

    /// Indirizzo del prossimo avviso da leggere, vedere [`crate::Controller::finish_events`].
    #[must_use]
    pub fn position(&self) -> u64 {
        self.address + (self.next * SIZE) as u64
    }
}

impl Iterator for EventRing {
    type Item = Event;

    /// Legge il prossimo avviso, se è già arrivato.
    fn next(&mut self) -> Option<Event> {
        let start = self.next * SIZE;
        let control: u32 = self.memory.read(start + 12);
        if control & 1 != self.cycle {
            return None;
        }
        // Il resto va letto dopo il valore che lo rende valido.
        fence(Ordering::Acquire);
        let parameter = self.memory.read_u64(start);
        let status = self.memory.read(start + 8);
        self.next += 1;
        if self.next == self.memory.length() / SIZE {
            (self.next, self.cycle) = (0, self.cycle ^ 1);
        }
        Some(Event::decode(parameter, status, control))
    }
}

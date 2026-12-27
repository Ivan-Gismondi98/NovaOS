//! Code dei pacchetti. La memoria comincia con le descrizioni; i pacchetti seguono dalla pagina dopo.

use core::sync::atomic::{Ordering, fence};

use nova_registers::Registers;

use crate::{COUNT, Model, QUEUE_LENGTH, SLOT};

/// Byte di una descrizione.
pub(crate) const ENTRY: usize = 16;
/// Stato, scritto dalla scheda nella seconda metà della descrizione.
const STATE: usize = 8;
const LENGTH: usize = 12;
/// La scheda ha finito.
const DONE: u32 = 1 << 0;

const _: () = assert!(COUNT * ENTRY <= PACKETS);
/// Inizio dei pacchetti.
const PACKETS: usize = 4096;

fn packet(index: usize) -> usize {
    PACKETS + index * SLOT
}

/// Pacchetti ricevuti.
#[derive(Debug)]
pub struct Incoming {
    memory: Registers,
    address: u64,
    /// Prossima descrizione che la scheda completerà.
    next: usize,
}

impl Incoming {
    /// Prepara la coda in `memory`, che la scheda raggiunge da `address`. Poi va affidata con
    /// [`crate::Card::offer`] e [`Self::tail`].
    ///
    /// # Panics
    ///
    /// Se la memoria non è di [`QUEUE_LENGTH`] byte.
    #[must_use]
    pub fn new(memory: Registers, address: u64) -> Self {
        assert_eq!(memory.length(), QUEUE_LENGTH, "memoria della coda");
        let queue = Self {
            memory,
            address,
            next: 0,
        };
        (0..COUNT).for_each(|index| queue.prepare(index));
        queue
    }

    fn prepare(&self, index: usize) {
        let entry = index * ENTRY;
        self.memory.write_u64(entry + STATE, 0);
        let address = self.address + packet(index) as u64;
        self.memory.write_u64(entry, address);
    }

    /// Descrizione che la scheda non può usare: sono sue tutte le altre.
    #[must_use]
    pub fn tail(&self) -> usize {
        (self.next + COUNT - 1) % COUNT
    }

    /// Copia il prossimo pacchetto ricevuto all'inizio di `target` e ne restituisce la lunghezza. Un
    /// pacchetto rovinato o più lungo di `target` va perso e la sua lunghezza è zero. Poi il posto torna
    /// disponibile, dopo [`crate::Card::offer`].
    pub fn take(&mut self, target: &mut [u8]) -> Option<usize> {
        /// La descrizione contiene la fine del pacchetto.
        const WHOLE: u32 = 1 << 1;
        const ERRORS: u32 = 0x9700_0000;
        let entry = self.next * ENTRY;
        let state: u32 = self.memory.read(entry + STATE);
        if state & DONE == 0 {
            return None;
        }
        // Il resto si legge solo dopo lo stato.
        fence(Ordering::Acquire);
        let length = usize::from(self.memory.read::<u16>(entry + LENGTH));
        let is_good = state & WHOLE != 0 && state & ERRORS == 0 && length <= SLOT;
        let target = target.get_mut(..length).filter(|_| is_good);
        let length = target.map_or(0, |target| {
            self.memory.read_bytes(packet(self.next), target);
            target.len()
        });
        self.prepare(self.next);
        self.next = (self.next + 1) % COUNT;
        fence(Ordering::SeqCst);
        Some(length)
    }
}

/// Pacchetti da inviare.
#[derive(Debug)]
pub struct Outgoing {
    memory: Registers,
    address: u64,
    model: Model,
    /// Primo pacchetto non ancora inviato, e quanti ce ne sono.
    first: usize,
    count: usize,
}

impl Outgoing {
    pub(crate) fn new(memory: Registers, address: u64, model: Model) -> Self {
        assert_eq!(memory.length(), QUEUE_LENGTH, "memoria della coda");
        Self {
            memory,
            address,
            model,
            first: 0,
            count: 0,
        }
    }

    /// Riprende i posti dei pacchetti inviati e indica se ce n'è almeno uno libero.
    pub fn has_room(&mut self) -> bool {
        while self.count > 0 && self.memory.read::<u32>(self.first * ENTRY + LENGTH) & DONE != 0 {
            self.first = (self.first + 1) % COUNT;
            self.count -= 1;
        }
        self.count < COUNT - 1
    }

    /// Aggiunge un pacchetto, che parte con [`crate::Card::send`] e il valore restituito.
    ///
    /// # Panics
    ///
    /// Se non c'è posto, o se il pacchetto è vuoto o supera [`SLOT`].
    pub fn push(&mut self, data: &[u8]) -> usize {
        /// Pacchetto intero, codice di controllo aggiunto dalla scheda, stato scritto alla fine.
        const COMMAND: u32 = 1 << 24 | 1 << 25 | 1 << 27;
        /// Descrizione estesa, che contiene dati.
        const EXTENDED: u32 = 1 << 29 | 3 << 20;
        assert!(self.count < COUNT - 1, "coda piena");
        assert!((1..=SLOT).contains(&data.len()), "pacchetto non valido");
        let index = (self.first + self.count) % COUNT;
        let entry = index * ENTRY;
        self.memory.write_bytes(packet(index), data);
        let length = data.len() as u32;
        // L'82574 conserva il formato semplice delle prime schede; l'82576 vuole anche la lunghezza totale.
        let (command, total) = match self.model {
            Model::I82574 => (COMMAND, 0),
            Model::I82576 => (COMMAND | EXTENDED, length << 14),
        };
        self.memory
            .write_u64(entry, self.address + packet(index) as u64);
        self.memory.write(entry + STATE, command | length);
        self.memory.write(entry + LENGTH, total);
        self.count += 1;
        // La scheda deve trovare la descrizione completa.
        fence(Ordering::SeqCst);
        (index + 1) % COUNT
    }
}

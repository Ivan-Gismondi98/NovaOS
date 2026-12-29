//! Code dei pacchetti. La memoria comincia con le descrizioni; i pacchetti seguono dalla pagina dopo.

use core::sync::atomic::{Ordering, fence};

use nova_registers::Registers;

use crate::{CHECKSUM, COUNT, QUEUE_LENGTH, SLOT};

/// Byte di una descrizione: stato, opzioni e indirizzo.
const ENTRY: usize = 16;
const ADDRESS: usize = 8;
/// La descrizione è della scheda.
const OWNED: u32 = 1 << 31;
/// Dopo questa si ricomincia dalla prima.
const LAST: u32 = 1 << 30;
/// La descrizione contiene l'inizio e la fine del pacchetto.
const WHOLE: u32 = 1 << 29 | 1 << 28;
const LENGTH: u32 = 0x1fff;

const _: () = assert!(COUNT * ENTRY <= PACKETS);
/// Inizio dei pacchetti.
const PACKETS: usize = 4096;
/// Byte del pacchetto più corto, senza il codice di controllo.
const SHORTEST: usize = 60;

fn packet(index: usize) -> usize {
    PACKETS + index * SLOT
}

fn end(index: usize) -> u32 {
    if index == COUNT - 1 { LAST } else { 0 }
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
    /// Prepara la coda in `memory`, che la scheda raggiunge da `address`, multiplo di 256.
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

    /// Affida un posto alla scheda.
    fn prepare(&self, index: usize) {
        let entry = index * ENTRY;
        self.memory.write(entry + 4, 0_u32);
        let address = self.address + packet(index) as u64;
        self.memory.write_u64(entry + ADDRESS, address);
        fence(Ordering::SeqCst);
        self.memory.write(entry, OWNED | end(index) | SLOT as u32);
    }

    /// Copia il prossimo pacchetto ricevuto all'inizio di `target` e ne restituisce la lunghezza. Un pacchetto rovinato o
    /// più lungo di `target` va perso e la sua lunghezza è zero. Poi il posto torna alla scheda.
    pub fn take(&mut self, target: &mut [u8]) -> Option<usize> {
        /// Le schede da 100 Mb/s segnalano gli errori un bit prima, dove le altre mettono quelli dei pacchetti corti.
        const ERRORS: u32 = 1 << 21 | 1 << 20;
        let state: u32 = self.memory.read(self.next * ENTRY);
        if state & OWNED != 0 {
            return None;
        }
        // Il resto si legge solo dopo lo stato.
        fence(Ordering::Acquire);
        let length = ((state & LENGTH) as usize).saturating_sub(CHECKSUM);
        let is_good = state & WHOLE == WHOLE && state & ERRORS == 0 && length <= SLOT;
        let target = target.get_mut(..length).filter(|_| is_good);
        let length = target.map_or(0, |target| {
            self.memory.read_bytes(packet(self.next), target);
            target.len()
        });
        self.prepare(self.next);
        self.next = (self.next + 1) % COUNT;
        Some(length)
    }
}

/// Pacchetti da inviare.
#[derive(Debug)]
pub struct Outgoing {
    memory: Registers,
    address: u64,
    /// Primo pacchetto non ancora inviato, e quanti ce ne sono.
    first: usize,
    count: usize,
}

impl Outgoing {
    /// Come [`Incoming::new`].
    ///
    /// # Panics
    ///
    /// Se la memoria non è di [`QUEUE_LENGTH`] byte.
    #[must_use]
    pub fn new(memory: Registers, address: u64) -> Self {
        assert_eq!(memory.length(), QUEUE_LENGTH, "memoria della coda");
        for index in 0..COUNT {
            memory.write(index * ENTRY, end(index));
        }
        Self {
            memory,
            address,
            first: 0,
            count: 0,
        }
    }

    /// Ci sono pacchetti non ancora partiti.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.count > 0
    }

    /// Riprende i posti dei pacchetti inviati e indica se ce n'è almeno uno libero.
    pub fn has_room(&mut self) -> bool {
        while self.count > 0 && self.memory.read::<u32>(self.first * ENTRY) & OWNED == 0 {
            self.first = (self.first + 1) % COUNT;
            self.count -= 1;
        }
        self.count < COUNT
    }

    /// Aggiunge un pacchetto, che parte con [`crate::Card::send`].
    ///
    /// # Panics
    ///
    /// Se non c'è posto, o se il pacchetto è vuoto o supera [`SLOT`].
    pub fn push(&mut self, data: &[u8]) {
        assert!(self.count < COUNT, "coda piena");
        assert!((1..=SLOT).contains(&data.len()), "pacchetto non valido");
        let index = (self.first + self.count) % COUNT;
        let (entry, place) = (index * ENTRY, packet(index));
        self.memory.write_bytes(place, data);
        // Non tutte le versioni allungano i pacchetti corti. I byte aggiunti non devono contenere altri dati.
        for offset in data.len()..SHORTEST {
            self.memory.write(place + offset, 0_u8);
        }
        let length = data.len().max(SHORTEST) as u32;
        self.memory.write(entry + 4, 0_u32);
        self.memory
            .write_u64(entry + ADDRESS, self.address + place as u64);
        // La scheda deve trovare la descrizione completa.
        fence(Ordering::SeqCst);
        self.memory
            .write(entry, OWNED | end(index) | WHOLE | length);
        fence(Ordering::SeqCst);
        self.count += 1;
    }
}

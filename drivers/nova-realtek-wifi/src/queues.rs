//! Memoria condivisa con la scheda: code dei messaggi da trasmettere, di quelli ricevuti e dei comandi.

use nova_registers::Registers;

use crate::Failure;
use crate::bus::{Access, Bus};
use crate::frame::{Description, INFORMATION, Information, Rate, Selection};

/// Posti di una coda in partenza.
pub(crate) const COUNT: usize = 64;
/// Byte per ogni messaggio in partenza, con la sua descrizione.
const SLOT: usize = 2048;
/// Posti della coda dei messaggi ricevuti.
const RECEIVED: usize = 128;
/// Byte che la scheda può scrivere per ogni messaggio ricevuto, e distanza tra uno e l'altro.
pub(crate) const RECEIVED_LENGTH: usize = 11478;
const RECEIVED_SLOT: usize = 12288;
/// Descrizione prima di ogni messaggio in partenza.
pub(crate) const DESCRIPTION: usize = 48;
/// Byte di un comando per il programma della scheda.
pub(crate) const COMMAND: usize = 32;
const COMMAND_SLOT: usize = 128;
/// Byte di una parte del programma, trasmessa in una volta.
pub(crate) const PART: usize = 4096;

/// Byte di un posto nelle code: descrizione e contenuto, ciascuno con lunghezza e indirizzo.
const ENTRY: usize = 16;
const RECEIVED_ENTRY: usize = 8;
const RING: usize = COUNT * ENTRY;

// Disposizione della memoria.
const RINGS: usize = 0;
const RECEIVED_RING: usize = RINGS + 8 * RING;
const COMMANDS: usize = RECEIVED_RING + 4096;
const PARTS: usize = COMMANDS + COUNT * COMMAND_SLOT;
const FRAMES: usize = PARTS + 8192;
const RECEIVED_FRAMES: usize = FRAMES + 2 * COUNT * SLOT;
/// Memoria da consegnare a [`crate::Card::new`], a un indirizzo multiplo di 4096 e sotto i 4 GiB.
pub const MEMORY: usize = RECEIVED_FRAMES + RECEIVED * RECEIVED_SLOT;

/// Il messaggio più lungo entra nel suo posto.
const _: () = assert!(DESCRIPTION + crate::MAX_FRAME <= SLOT);

/// Una coda in partenza. Il valore è la sua posizione nella memoria.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Queue {
    /// Dati.
    Data = 0,
    /// Messaggi con cui si entra in una rete.
    Management = 1,
    Commands = 2,
}

/// Registri di una coda: quantità di posti, indirizzo e posizione.
struct Ring {
    count: u16,
    address: u16,
    position: u16,
}

const fn ring(count: u16, address: u16, position: u16) -> Ring {
    Ring {
        count,
        address,
        position,
    }
}

/// Le prime tre seguono [`Queue`]; la scheda vuole anche le altre, che restano vuote.
const DATA: Ring = ring(0x388, 0x328, 0x3a8);
const MANAGEMENT: Ring = ring(0x380, 0x310, 0x3b0);
const COMMAND_QUEUE: Ring = ring(0x1328, 0x1320, 0x132c);
const BACKGROUND: Ring = ring(0x38a, 0x330, 0x3ac);
const VOICE: Ring = ring(0x384, 0x318, 0x3a0);
const VIDEO: Ring = ring(0x386, 0x320, 0x3a4);
const URGENT: Ring = ring(0x38c, 0x340, 0x3b8);
const INCOMING: Ring = ring(0x382, 0x338, 0x3b4);
/// La coda degli annunci ha un posto solo, usato per consegnare il programma.
const BEACON_ADDRESS: u16 = 0x308;
const BEACON_RING: usize = 7;

impl Queue {
    fn ring(self) -> &'static Ring {
        match self {
            Self::Data => &DATA,
            Self::Management => &MANAGEMENT,
            Self::Commands => &COMMAND_QUEUE,
        }
    }
}

/// Le posizioni nei registri sono di 12 bit: quella del programma in basso, quella della scheda in alto.
const POSITION: u32 = 0xfff;

#[derive(Debug)]
pub(crate) struct Queues {
    memory: Registers,
    address: u32,
    /// Prossimo posto da riempire di ogni [`Queue`].
    next: [usize; 3],
    received: usize,
}

impl Queues {
    /// `None` se la memoria è troppo piccola o la scheda non la può raggiungere.
    pub(crate) fn new(memory: Registers, address: u64) -> Option<Self> {
        let is_reachable = address.is_multiple_of(4096)
            && u32::try_from(address + memory.length() as u64).is_ok()
            && memory.length() >= MEMORY;
        is_reachable.then_some(Self {
            memory,
            address: address as u32,
            next: [0; 3],
            received: 0,
        })
    }

    fn address(&self, offset: usize) -> u32 {
        self.address + offset as u32
    }

    /// Svuota le code e le consegna alla scheda, che deve essere appena accesa o spenta.
    pub(crate) fn reset(&mut self, bus: &mut impl Bus) {
        self.next = [0; 3];
        self.received = 0;
        for index in 0..RECEIVED {
            self.arm(index);
        }
        bus.change8(0x303, 0, 0xf7);
        bus.write32(BEACON_ADDRESS, self.address(RINGS + BEACON_RING * RING));
        for (place, ring) in [
            (Queue::Commands as usize, &COMMAND_QUEUE),
            (3, &BACKGROUND),
            (Queue::Data as usize, &DATA),
            (4, &VOICE),
            (5, &VIDEO),
            (Queue::Management as usize, &MANAGEMENT),
            (6, &URGENT),
        ] {
            bus.write16(ring.count, COUNT as u16);
            bus.write32(ring.address, self.address(RINGS + place * RING));
        }
        bus.write16(INCOMING.count, RECEIVED as u16);
        bus.write32(INCOMING.address, self.address(RECEIVED_RING));
        // Azzera le posizioni di tutte le code.
        bus.write32(0x39c, u32::MAX);
        bus.change32(0x1330, 0, 1 << 16 | 1 << 8);
        // Annulla ciò che la scheda stava copiando.
        bus.change32(0x300, 0, 1 << 20 | 1 << 15);
    }

    /// Prepara la consegna di una parte del programma. La descrizione contiene solo la lunghezza.
    pub(crate) fn put_part(&mut self, data: &[u8]) {
        let description = Description::frame(data, Selection::Beacon, Rate::M1);
        self.memory.write_bytes(PARTS, &description.encode());
        self.memory.write_bytes(PARTS + DESCRIPTION, data);
        self.fill(RINGS + BEACON_RING * RING, PARTS, data.len(), 1 << 15);
    }

    /// Mette un messaggio in una coda e avverte la scheda. Falso se non c'è posto.
    pub(crate) fn send(
        &mut self,
        bus: &mut impl Bus,
        queue: Queue,
        description: Description,
        data: &[u8],
    ) -> Result<bool, Failure> {
        if !self.has_room(bus, queue)? {
            return Ok(false);
        }
        let place = self.next[queue as usize];
        let (start, slot) = match queue {
            Queue::Commands => (COMMANDS, COMMAND_SLOT),
            _ => (FRAMES + queue as usize * COUNT * SLOT, SLOT),
        };
        let buffer = start + place * slot;
        assert!(DESCRIPTION + data.len() <= slot, "messaggio troppo lungo");
        self.memory.write_bytes(buffer, &description.encode());
        self.memory.write_bytes(buffer + DESCRIPTION, data);
        let entry = RINGS + queue as usize * RING + place * ENTRY;
        self.fill(entry, buffer, data.len(), 0);
        self.next[queue as usize] = (place + 1) % COUNT;
        bus.write16(queue.ring().position, self.next[queue as usize] as u16);
        Ok(true)
    }

    /// Vero se la coda accetta un altro messaggio.
    pub(crate) fn has_room(&self, bus: &mut impl Bus, queue: Queue) -> Result<bool, Failure> {
        let done = (bus.read32(queue.ring().position) >> 16 & POSITION) as usize;
        if done >= COUNT {
            return Err(Failure("la scheda ha perso le proprie code"));
        }
        // Un posto resta libero: una coda piena sembrerebbe vuota.
        Ok((self.next[queue as usize] + 1) % COUNT != done)
    }

    fn fill(&self, entry: usize, buffer: usize, length: usize, flags: u16) {
        // In unità di 128 byte, per i conti della scheda.
        let units = (DESCRIPTION + length - 1) / 128 + 1;
        let words = [
            DESCRIPTION as u32 | u32::from(units as u16 | flags) << 16,
            self.address(buffer),
            length as u32,
            self.address(buffer + DESCRIPTION),
        ];
        for (index, word) in words.into_iter().enumerate() {
            self.memory.write(entry + index * 4, word);
        }
    }

    /// Copia in `target` il prossimo messaggio ricevuto, con le sue informazioni. `None` se non ce ne sono.
    pub(crate) fn receive<'a>(
        &mut self,
        bus: &mut impl Bus,
        target: &'a mut [u8],
    ) -> Result<Option<&'a [u8]>, Failure> {
        let written = (bus.read32(INCOMING.position) >> 16 & POSITION) as usize;
        if written >= RECEIVED {
            return Err(Failure("la scheda ha perso le proprie code"));
        }
        if written == self.received {
            return Ok(None);
        }
        let place = self.received;
        let start = RECEIVED_FRAMES + place * RECEIVED_SLOT;
        let length = target.len().min(RECEIVED_LENGTH);
        // Prima le informazioni, che dicono quanto è lungo il resto.
        let (head, rest) = target[..length].split_at_mut(INFORMATION);
        self.memory.read_bytes(start, head);
        let needed = Information::decode(head).map_or(0, |information| information.end());
        let rest_length = needed.saturating_sub(INFORMATION).min(rest.len());
        self.memory
            .read_bytes(start + INFORMATION, &mut rest[..rest_length]);
        self.arm(place);
        self.received = (place + 1) % RECEIVED;
        bus.write16(INCOMING.position, self.received as u16);
        Ok(Some(&target[..INFORMATION + rest_length]))
    }

    /// Rende alla scheda un posto per i messaggi ricevuti.
    fn arm(&self, place: usize) {
        let entry = RECEIVED_RING + place * RECEIVED_ENTRY;
        let buffer = RECEIVED_FRAMES + place * RECEIVED_SLOT;
        self.memory.write(entry, RECEIVED_LENGTH as u32);
        self.memory.write(entry + 4, self.address(buffer));
    }
}

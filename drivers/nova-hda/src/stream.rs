//! Suono nella memoria che un flusso percorre in continuazione.
//!
//! La memoria inizia con l'elenco dei periodi per la scheda, seguito dai periodi. Le posizioni sono
//! contate dall'avvio del flusso, senza ricominciare a ogni giro.

use nova_registers::Registers;
use nova_sound::{PERIOD_LENGTH, SLOTS};

/// Memoria di un flusso, in pagine intere.
pub const STREAM_LENGTH: usize = (LIST_LENGTH + COUNT * SLOT).next_multiple_of(4096);

const COUNT: usize = SLOTS as usize;
const LIST_LENGTH: usize = 512;
/// Distanza tra due periodi: la scheda li vuole allineati a 128 byte.
const SLOT: usize = 1024;

const _: () = assert!(COUNT * 16 <= LIST_LENGTH && PERIOD_LENGTH <= SLOT);

/// Periodi di silenzio dopo i quali fermare il flusso, tre secondi: tra due suoni vicini la scheda non riparte, e
/// ciò che ha già letto fa in tempo a uscire.
const QUIET: u64 = 600;

/// Periodi di silenzio entro i quali un suono si considera interrotto da un ritardo, e non finito.
const RECENT: u64 = 16;
/// Distanza da cui riprende un suono interrotto, 40 millisecondi: una pausa sola invece di molte, finché dura il ritardo.
const REFILL: u64 = 8;

const SILENCE: [u8; PERIOD_LENGTH] = [0; PERIOD_LENGTH];

/// Memoria di un flusso e punto raggiunto dalla scheda.
#[derive(Debug)]
struct Ring {
    memory: Registers,
    /// Periodo che la scheda sta leggendo o scrivendo.
    current: u64,
    /// Vero quando la scheda è vicina alla fine del periodo.
    is_ending: bool,
}

impl Ring {
    /// `address` è l'indirizzo della memoria per la scheda.
    fn new(memory: Registers, address: u64) -> Self {
        assert!(memory.length() >= STREAM_LENGTH, "memoria del flusso corta");
        const NOTIFY: u32 = 1;
        let ring = Self {
            memory,
            current: 0,
            is_ending: false,
        };
        for index in 0..COUNT {
            let entry = index * 16;
            memory.write_u64(entry, address + Self::place(index as u64) as u64);
            memory.write(entry + 8, PERIOD_LENGTH as u32);
            memory.write(entry + 12, NOTIFY);
        }
        ring
    }

    fn place(slot: u64) -> usize {
        LIST_LENGTH + (slot % COUNT as u64) as usize * SLOT
    }

    /// Registra la posizione comunicata dalla scheda, che può averla scelta a caso.
    fn update(&mut self, position: u32) {
        let position = position % (SLOTS * PERIOD_LENGTH as u32);
        let slot = u64::from(position / PERIOD_LENGTH as u32);
        let count = COUNT as u64;
        self.current += (slot + count - self.current % count) % count;
        self.is_ending = position as usize % PERIOD_LENGTH > PERIOD_LENGTH - MARGIN;
    }

    fn write(&self, slot: u64, data: &[u8; PERIOD_LENGTH]) {
        self.memory.write_bytes(Self::place(slot), data);
    }
}

/// Suono da riprodurre. La scheda non si ferma quando mancano periodi: al loro posto trova silenzio.
#[derive(Debug)]
pub struct Playback {
    ring: Ring,
    /// Primo periodo affidato e non ancora concluso, e primo posto dopo l'ultimo.
    waiting: core::ops::Range<u64>,
    /// Posti che contengono un periodo, un bit ciascuno. Tra quelli in attesa ci può essere silenzio.
    filled: u32,
    is_running: bool,
}

/// Parte finale di un periodo, in byte, in cui la scheda può già leggere l'inizio del successivo.
const MARGIN: usize = PERIOD_LENGTH / 2;

impl Playback {
    /// # Panics
    ///
    /// Se la memoria è più corta di [`STREAM_LENGTH`].
    #[must_use]
    pub fn new(memory: Registers, address: u64) -> Self {
        Self {
            ring: Ring::new(memory, address),
            waiting: 0..0,
            filled: 0,
            is_running: false,
        }
    }

    #[must_use]
    pub fn is_running(&self) -> bool {
        self.is_running
    }

    /// Il flusso è appena partito, dall'inizio della memoria.
    pub fn set_running(&mut self) {
        self.is_running = true;
    }

    /// Il flusso è fermo e ripartirà dall'inizio. I periodi in attesa vanno persi.
    pub fn set_stopped(&mut self) {
        for slot in 0..COUNT as u64 {
            self.ring.write(slot, &SILENCE);
        }
        self.ring.current = 0;
        self.ring.is_ending = false;
        self.waiting = 0..0;
        self.filled = 0;
        self.is_running = false;
    }

    /// Registra la posizione della scheda e restituisce quanti periodi ha concluso.
    pub fn update(&mut self, position: u32) -> u64 {
        self.ring.update(position);
        let end = self.ring.current.min(self.waiting.end);
        let done = self.waiting.start.min(end)..end;
        self.waiting.start = self.waiting.start.max(end);
        self.erase(done)
    }

    /// Un posto già suonato torna silenzioso, perché la scheda ci ripasserà. Restituisce quanti contenevano un periodo.
    fn erase(&mut self, slots: core::ops::Range<u64>) -> u64 {
        let mut count = 0;
        for slot in slots {
            self.ring.write(slot, &SILENCE);
            count += u64::from(self.filled & Self::bit(slot) != 0);
            self.filled &= !Self::bit(slot);
        }
        count
    }

    fn bit(slot: u64) -> u32 {
        1 << (slot % COUNT as u64)
    }

    /// Posto del prossimo periodo.
    fn next(&self) -> u64 {
        if !self.is_running {
            return self.waiting.end;
        }
        // Con periodi in attesa il successivo va bene finché la fine di quello in uso è lontana.
        let lead = if !self.waiting.is_empty() {
            1 + u64::from(self.ring.is_ending)
        } else if self.waiting.end > 0 && self.ring.current < self.waiting.end + RECENT {
            REFILL
        } else {
            2
        };
        self.waiting.end.max(self.ring.current + lead)
    }

    /// Vero se c'è posto per un periodo.
    #[must_use]
    pub fn has_room(&self) -> bool {
        // Il posto prima di quello in uso resta libero, per distinguere la memoria piena da quella vuota.
        self.next() < self.ring.current + COUNT as u64 - 1
    }

    /// Accoda un periodo. Deve esserci posto, e la posizione della scheda deve essere recente: se il driver è in ritardo
    /// si sente una pausa, ma nessun periodo si perde o esce fuori posto.
    pub fn push(&mut self, data: &[u8; PERIOD_LENGTH]) {
        let slot = self.next();
        self.ring.write(slot, data);
        self.filled |= Self::bit(slot);
        if self.waiting.is_empty() {
            self.waiting.start = slot;
        }
        self.waiting.end = slot + 1;
    }

    /// Abbandona i periodi in attesa: la scheda trova subito silenzio.
    pub fn clear(&mut self) {
        self.erase(self.waiting.clone());
        self.waiting.start = self.waiting.end;
    }

    /// Vero se la scheda ha riprodotto abbastanza silenzio da poterla fermare senza perdere suono.
    #[must_use]
    pub fn can_stop(&self) -> bool {
        self.is_running && self.waiting.is_empty() && self.ring.current >= self.waiting.end + QUIET
    }
}

/// Suono registrato.
#[derive(Debug)]
pub struct Capture {
    ring: Ring,
    /// Primo periodo non ancora letto.
    next: u64,
}

impl Capture {
    /// # Panics
    ///
    /// Se la memoria è più corta di [`STREAM_LENGTH`].
    #[must_use]
    pub fn new(memory: Registers, address: u64) -> Self {
        Self {
            ring: Ring::new(memory, address),
            next: 0,
        }
    }

    /// Il flusso è fermo e ripartirà dall'inizio.
    pub fn set_stopped(&mut self) {
        self.ring.current = 0;
        self.next = 0;
    }

    /// Copia il prossimo periodo registrato per intero, se c'è. `position` legge la posizione della scheda: se intanto è
    /// arrivata al posto copiato, che riscrive, si riprende la volta dopo da un periodo più recente.
    pub fn take(&mut self, target: &mut [u8; PERIOD_LENGTH], position: impl Fn() -> u32) -> bool {
        const KEPT: u64 = COUNT as u64 / 2;
        self.ring.update(position());
        if self.next >= self.ring.current {
            return false;
        }
        self.ring.memory.read_bytes(Ring::place(self.next), target);
        self.ring.update(position());
        if self.ring.current - self.next >= COUNT as u64 {
            self.next = self.ring.current - KEPT;
            return false;
        }
        self.next += 1;
        true
    }
}

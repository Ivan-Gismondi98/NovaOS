//! Coda di un canale per il controller (`QH`) e pacchetti che contiene (`TD`).
//!
//! Qui ogni trasferimento è un solo pacchetto. Una coda ne contiene pochi rispetto a un lavoro lungo: quando sono finiti
//! [`UhciQueue`] prepara i successivi, finché il lavoro non è concluso.

use core::cell::Cell;
use core::sync::atomic::{Ordering, fence};

use nova_registers::Registers;
use nova_usb::Transfer;
use nova_usb_engine::{Kind, MAX_PARTS, Part, Queue, Report, Target, Toggle};
use nova_xhci::{Outcome, Speed};

/// Coda successiva e primo pacchetto da trasmettere.
const NEXT: usize = 0;
const FIRST: usize = 4;
/// Byte dell'inizio di una coda, e di un pacchetto. Gli indirizzi sono multipli di 16.
pub(crate) const HEAD: usize = 16;
const PACKET: usize = 16;
/// Pacchetti preparati insieme: a 12 Mbit/s durano più di 6 millisecondi.
const PACKETS: usize = (UhciQueue::BYTES - HEAD) / PACKET;

/// Non c'è altro.
const END: u32 = 1;
const IS_QUEUE: u32 = 1 << 1;
/// Dopo un pacchetto si prosegue nella stessa coda, senza attendere il millisecondo successivo.
const CONTINUE: u32 = 1 << 2;
const ADDRESS: u32 = !0xf;

/// Byte trasmessi, meno uno.
const LENGTH: u32 = 0x7ff;
const BIT_STUFFING: u32 = 1 << 17;
const TIMED_OUT: u32 = 1 << 18;
const TOO_LONG: u32 = 1 << 20;
const NO_MEMORY: u32 = 1 << 21;
const STALLED: u32 = 1 << 22;
const ERRORS: u32 = BIT_STUFFING | TIMED_OUT | TOO_LONG | NO_MEMORY | STALLED;
const ACTIVE: u32 = 1 << 23;
const IS_LOW: u32 = 1 << 26;
/// Tre tentativi prima di rinunciare.
const ATTEMPTS: u32 = 3 << 27;
/// Un pacchetto più breve del previsto ferma la coda.
const STOP_IF_SHORT: u32 = 1 << 29;

/// Punto raggiunto in un lavoro: parte e byte già affidati al controller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Position {
    part: usize,
    done: u32,
}

/// Lavoro in corso.
#[derive(Clone, Copy, Debug)]
struct Job {
    parts: [Part; MAX_PARTS],
    count: usize,
    left: [u32; MAX_PARTS],
    /// Dove cominciano i pacchetti preparati.
    start: Position,
    packets: usize,
}

/// Coda di un canale.
#[derive(Debug)]
pub struct UhciQueue {
    memory: Registers,
    pub(crate) address: u32,
    transfer: Transfer,
    /// Posto tra i canali del dispositivo.
    place: u8,
    device: Cell<u8>,
    is_low: Cell<bool>,
    /// Byte di un pacchetto, al massimo.
    packet: Cell<u32>,
    /// Alternanza del prossimo pacchetto.
    toggle: Cell<bool>,
    job: Cell<Option<Job>>,
}

impl UhciQueue {
    pub(crate) const BYTES: usize = 2048;

    pub(crate) fn next(&self) -> u32 {
        next_of(&self.memory)
    }

    pub(crate) fn set_next(&self, next: u32) {
        set_next_of(&self.memory, next);
    }

    fn write_packet(&self, index: usize, offset: usize, value: u32) {
        self.memory.write(HEAD + index * PACKET + offset, value);
    }

    fn status(&self, index: usize) -> u32 {
        self.memory.read(HEAD + index * PACKET + 4)
    }

    /// Byte del pacchetto che comincia qui, e punto successivo.
    fn step(&self, job: &Job, position: Position) -> (u32, Position) {
        let part = &job.parts[position.part];
        let length = (part.length - position.done).min(self.packet.get());
        let done = position.done + length;
        // Anche una parte vuota è un pacchetto.
        let next = if done == part.length {
            Position {
                part: position.part + 1,
                done: 0,
            }
        } else {
            Position { done, ..position }
        };
        (length, next)
    }

    /// Affida al controller i pacchetti successivi. Quelli precedenti sono finiti.
    fn fill(&self, mut job: Job) {
        let (mut position, mut toggle) = (job.start, self.toggle.get());
        let mut packets = 0;
        while packets < PACKETS && position.part < job.count {
            let part = &job.parts[position.part];
            if position.done == 0 {
                toggle = match part.toggle {
                    Toggle::Next => toggle,
                    Toggle::First => false,
                    Toggle::Second => true,
                };
            }
            if packets == 0 {
                self.toggle.set(toggle);
            }
            let (length, next) = self.step(&job, position);
            let (identifier, short) = match part.kind {
                Kind::Setup => (0x2d, 0),
                Kind::Out => (0xe1, 0),
                Kind::In => (0x69, STOP_IF_SHORT),
            };
            let speed = if self.is_low.get() { IS_LOW } else { 0 };
            let token = identifier
                | u32::from(self.device.get()) << 8
                | u32::from(self.place / 2) << 15
                | u32::from(toggle) << 19
                | (length.wrapping_sub(1) & LENGTH) << 21;
            let following = self.packet_address(packets + 1) | CONTINUE;
            for (offset, value) in [
                (0, following),
                (4, ACTIVE | ATTEMPTS | short | speed),
                (8, token),
                (12, part.address + position.done),
            ] {
                self.write_packet(packets, offset, value);
            }
            (position, toggle, packets) = (next, !toggle, packets + 1);
        }
        self.write_packet(packets - 1, 0, END);
        job.packets = packets;
        self.job.set(Some(job));
        fence(Ordering::SeqCst);
        // Finché la coda è vuota o ferma il controller non la modifica. Da qui comincia.
        self.memory.write(FIRST, self.packet_address(0));
        fence(Ordering::SeqCst);
    }

    fn packet_address(&self, index: usize) -> u32 {
        self.address + (HEAD + index * PACKET) as u32
    }

    /// Esamina i pacchetti affidati. `None` se il controller non ha finito, altrimenti il punto raggiunto.
    fn examine(&self, job: &mut Job) -> Option<Result<Position, (usize, Outcome)>> {
        let (mut position, mut toggle) = (job.start, self.toggle.get());
        for index in 0..job.packets {
            let status = self.status(index);
            if status & ACTIVE != 0 {
                return None;
            }
            if status & ERRORS != 0 {
                return Some(Err((position.part, outcome(status))));
            }
            let part = &job.parts[position.part];
            let is_new = position.done == 0;
            toggle = match part.toggle {
                Toggle::First if is_new => true,
                Toggle::Second if is_new => false,
                _ => !toggle,
            };
            let (length, next) = self.step(job, position);
            let done = (status.wrapping_add(1) & LENGTH).min(length);
            job.left[position.part] -= done;
            if done < length && part.kind == Kind::In {
                self.toggle.set(toggle);
                // In una richiesta di controllo manca ancora la conferma. Altrove il lavoro finisce qui.
                let part = match self.transfer {
                    Transfer::Control => position.part + 1,
                    _ => job.count,
                };
                return Some(Ok(Position { part, done: 0 }));
            }
            position = next;
        }
        // L'ultimo pacchetto è finito, ma il controller deve ancora scriverlo nella coda.
        if self.memory.read::<u32>(FIRST) & END == 0 {
            return None;
        }
        self.toggle.set(toggle);
        Some(Ok(position))
    }
}

impl Queue for UhciQueue {
    const LENGTH: usize = Self::BYTES;
    const PART: u32 = 4096;
    const PARTS: usize = MAX_PARTS;

    fn new(
        (memory, address): (Registers, u32),
        place: u8,
        channel: &nova_xhci::Channel,
        target: &Target,
        _: usize,
    ) -> Self {
        for word in 0..Self::LENGTH / 4 {
            memory.write(4 * word, 0_u32);
        }
        write_anchor(&memory, 0);
        let created = Self {
            memory,
            address,
            transfer: channel.transfer,
            place,
            device: Cell::new(0),
            is_low: Cell::new(false),
            packet: Cell::new(8),
            toggle: Cell::new(false),
            job: Cell::new(None),
        };
        created.describe(target, channel.packet);
        created
    }

    fn describe(&self, target: &Target, packet: u16) {
        self.device.set(target.address & 0x7f);
        self.is_low.set(target.speed == Speed::Low);
        // Il controller si ferma se gli si chiede un pacchetto troppo lungo.
        self.packet.set(u32::from(packet).clamp(1, 1023));
    }

    fn submit(&self, parts: &[Part]) {
        let Some(first) = parts.first() else {
            return;
        };
        let mut job = Job {
            parts: [*first; MAX_PARTS],
            count: parts.len(),
            left: [0; MAX_PARTS],
            start: Position::default(),
            packets: 0,
        };
        for (index, part) in parts.iter().enumerate() {
            (job.parts[index], job.left[index]) = (*part, part.length);
        }
        self.fill(job);
    }

    fn poll(&self, _: usize) -> Option<Report> {
        // Ciò che è stato esaminato vale solo se il controller ha finito.
        let mut job = self.job.get()?;
        let failure = match self.examine(&mut job)? {
            Ok(position) if position.part < job.count => {
                job.start = position;
                self.fill(job);
                return None;
            }
            Ok(_) => None,
            Err(failure) => Some(failure),
        };
        fence(Ordering::Acquire);
        self.job.set(None);
        Some(Report {
            left: job.left,
            failure,
        })
    }

    fn restart(&self) {
        self.job.set(None);
        self.toggle.set(false);
        self.memory.write(FIRST, END);
        fence(Ordering::SeqCst);
    }
}

fn outcome(status: u32) -> Outcome {
    // A destra i codici della specifica xHCI. Un rifiuto arriva da solo; dopo tre errori invece si aggiunge a quelli.
    if status & TOO_LONG != 0 {
        Outcome::Failed(3)
    } else if status & NO_MEMORY != 0 {
        Outcome::Failed(2)
    } else if status & (TIMED_OUT | BIT_STUFFING) != 0 {
        Outcome::Failed(4)
    } else {
        Outcome::Stalled
    }
}

/// Scrive una coda vuota, a cui si collegano le altre.
pub(crate) fn write_anchor(memory: &Registers, next: u32) {
    set_next_of(memory, next);
    memory.write(FIRST, END);
}

pub(crate) fn next_of(memory: &Registers) -> u32 {
    let next: u32 = memory.read(NEXT);
    if next & END != 0 { 0 } else { next & ADDRESS }
}

pub(crate) fn set_next_of(memory: &Registers, next: u32) {
    let value = if next == 0 { END } else { next | IS_QUEUE };
    memory.write(NEXT, value);
}

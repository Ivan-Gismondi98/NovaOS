//! Coda di un canale per il controller (`ED`) e trasferimenti che contiene (`TD`).

use core::sync::atomic::{Ordering, fence};

use nova_registers::Registers;
use nova_usb::Transfer;
use nova_usb_engine::{Kind, MAX_PARTS, Part, Queue, Report, Target, Toggle};
use nova_xhci::{Outcome, Speed};

/// Posti nella coda.
const DEVICE: usize = 0;
/// Trasferimento a cui fermarsi.
const TAIL: usize = 4;
const HEAD: usize = 8;
const NEXT: usize = 12;
/// Byte di una coda e di un trasferimento.
pub(crate) const SIZE: usize = 16;

/// Il controller salta la coda.
const SKIP: u32 = 1 << 14;
/// La coda è ferma per un errore. Sta nell'indirizzo del prossimo trasferimento, con l'alternanza dei pacchetti.
const HALTED: u32 = 1;
const CARRY: u32 = 1 << 1;
const ADDRESS: u32 = !0xf;

/// Trasferimento mai eseguito, a cui la coda si ferma.
const STOP: usize = MAX_PARTS;

/// Dati più brevi del previsto non sono un errore.
const ROUNDING: u32 = 1 << 18;
/// Nessun interrupt alla fine.
const SILENT: u32 = 7 << 21;
/// Esito di un trasferimento non ancora eseguito.
const NOT_DONE: u32 = 0xf << 28;

/// Coda di un canale.
#[derive(Debug)]
pub struct OhciQueue {
    memory: Registers,
    pub(crate) address: u32,
    transfer: Transfer,
    /// Posto tra i canali del dispositivo.
    place: u8,
}

impl OhciQueue {
    pub(crate) fn next(&self) -> u32 {
        next_of(&self.memory)
    }

    pub(crate) fn set_next(&self, next: u32) {
        set_next_of(&self.memory, next);
    }

    /// Il controller non la esegue più.
    pub(crate) fn skip(&self) {
        let value: u32 = self.memory.read(DEVICE);
        self.memory.write(DEVICE, value | SKIP);
        fence(Ordering::SeqCst);
    }

    fn part_address(&self, part: usize) -> u32 {
        self.address + (SIZE * (part + 1)) as u32
    }

    fn write_part(&self, part: usize, offset: usize, value: u32) {
        self.memory.write(SIZE * (part + 1) + offset, value);
    }

    fn read_part(&self, part: usize, offset: usize) -> u32 {
        self.memory.read(SIZE * (part + 1) + offset)
    }

    fn head(&self) -> u32 {
        self.memory.read(HEAD)
    }
}

impl Queue for OhciQueue {
    const LENGTH: usize = 512;
    /// Comunque sia disposta, una parte occupa due pagine: di più un trasferimento non può.
    const PART: u32 = 4096;
    const PARTS: usize = MAX_PARTS;

    fn new(
        (memory, address): (Registers, u32),
        place: u8,
        channel: &nova_xhci::Channel,
        target: &Target,
        _: usize,
    ) -> Self {
        const { assert!((STOP + 2) * SIZE <= Self::LENGTH) };
        for word in 0..Self::LENGTH / 4 {
            memory.write(4 * word, 0_u32);
        }
        let created = Self {
            memory,
            address,
            transfer: channel.transfer,
            place,
        };
        memory.write(TAIL, created.part_address(STOP));
        memory.write(HEAD, created.part_address(STOP));
        created.describe(target, channel.packet);
        created
    }

    fn describe(&self, target: &Target, packet: u16) {
        // Per le richieste di controllo la direzione la dice ogni trasferimento.
        let direction = match (self.transfer, self.place % 2) {
            (Transfer::Control, _) => 0,
            (_, 0) => 1,
            _ => 2,
        };
        let value = u32::from(target.address)
            | u32::from(self.place / 2) << 7
            | direction << 11
            | u32::from(target.speed == Speed::Low) << 13
            | u32::from(packet & 0x7ff) << 16;
        self.memory.write(DEVICE, value);
    }

    fn submit(&self, parts: &[Part]) {
        for (index, part) in parts.iter().enumerate() {
            let is_last = index + 1 == parts.len();
            // Se una parte in mezzo è più breve le successive non devono partire: il controller ferma la coda.
            let is_flexible = is_last || self.transfer == Transfer::Control;
            let next = if is_last { STOP } else { index + 1 };
            let kind = match part.kind {
                Kind::Setup => 0,
                Kind::Out => 1,
                Kind::In => 2,
            };
            let toggle = match part.toggle {
                Toggle::Next => 0,
                Toggle::First => 2,
                Toggle::Second => 3,
            };
            let rounding = if is_flexible { ROUNDING } else { 0 };
            let state = NOT_DONE | SILENT | rounding | kind << 19 | toggle << 24;
            let (start, end) = if part.length == 0 {
                (0, 0)
            } else {
                (part.address, part.address + (part.length - 1))
            };
            for (offset, value) in [
                (0, state),
                (4, start),
                (8, self.part_address(next)),
                (12, end),
            ] {
                self.write_part(index, offset, value);
            }
        }
        fence(Ordering::SeqCst);
        // Finché la coda è vuota o ferma il controller non la modifica. Da qui comincia.
        let carry = self.head() & CARRY;
        self.memory.write(HEAD, self.part_address(0) | carry);
        fence(Ordering::SeqCst);
    }

    fn poll(&self, count: usize) -> Option<Report> {
        let head = self.head();
        let is_halted = head & HALTED != 0;
        if !is_halted && head & ADDRESS != self.part_address(STOP) {
            return None;
        }
        fence(Ordering::Acquire);
        let mut report = Report {
            left: [0; MAX_PARTS],
            failure: None,
        };
        let mut is_over = false;
        for index in 0..count {
            let (start, end) = (self.read_part(index, 4), self.read_part(index, 12));
            report.left[index] = if start == 0 { 0 } else { end - start + 1 };
            if is_over {
                continue;
            }
            match self.read_part(index, 0) >> 28 {
                0 => {}
                UNDERRUN => is_over = true,
                code => {
                    report.failure = Some((index, outcome(code)));
                    is_over = true;
                }
            }
        }
        if is_halted && !is_over {
            report.failure = Some((count - 1, Outcome::Failed(4)));
        }
        if report.failure.is_none() {
            // Dopo dati più brevi del previsto la coda è ferma, ma i pacchetti continuano ad alternarsi.
            let stop = self.part_address(STOP);
            self.memory.write(HEAD, stop | head & CARRY);
        }
        Some(report)
    }

    fn restart(&self) {
        self.memory.write(HEAD, self.part_address(STOP));
        fence(Ordering::SeqCst);
    }
}

/// Dati più brevi del previsto.
const UNDERRUN: u32 = 9;

fn outcome(code: u32) -> Outcome {
    // A sinistra i codici della specifica OHCI, a destra quelli della xHCI.
    match code {
        4 => Outcome::Stalled,
        8 => Outcome::Failed(3),
        12 | 13 => Outcome::Failed(2),
        _ => Outcome::Failed(4),
    }
}

/// Scrive una coda sempre saltata, a cui si collegano le altre.
pub(crate) fn write_anchor(memory: &Registers, next: u32) {
    for (offset, value) in [(DEVICE, SKIP), (TAIL, 0), (HEAD, 0), (NEXT, next)] {
        memory.write(offset, value);
    }
}

pub(crate) fn next_of(memory: &Registers) -> u32 {
    memory.read(NEXT)
}

pub(crate) fn set_next_of(memory: &Registers, next: u32) {
    memory.write(NEXT, next);
}

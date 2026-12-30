//! Un canale di un dispositivo: la sua coda per il controller (`QH`) e i trasferimenti che contiene (`qTD`).

use core::sync::atomic::{Ordering, fence};

use nova_registers::Registers;
use nova_usb::Transfer;
use nova_usb_engine::{Kind, MAX_PARTS, Part, Queue, Report, Target, Toggle};
use nova_xhci::{Outcome, Speed};

/// Byte della memoria di un canale.
pub(crate) const LENGTH: usize = 512;
/// Posti nella coda.
const NEXT: usize = 0;
const DEVICE: usize = 4;
const TIMES: usize = 8;
const FIRST_WORK: usize = 16;
const OTHER_WORK: usize = 20;
const STATE: usize = 24;

/// Trasferimenti: distanza dall'inizio e tra loro.
const PARTS: usize = 128;
const PART: usize = 64;
/// Byte di ogni trasferimento, al massimo: comunque siano disposti occupano cinque pagine.
const PART_BYTES: u32 = 16 * 1024;
/// Trasferimento mai attivo: ci si arriva quando i dati sono meno del previsto.
const STOP: usize = 5;
const _: () = assert!(PARTS + (STOP + 1) * PART <= LENGTH);

/// Indirizzo assente.
pub(crate) const NONE: u32 = 1;
/// L'indirizzo è quello di una coda.
pub(crate) const QUEUE: u32 = 1 << 1;

const ACTIVE: u32 = 1 << 7;
const HALTED: u32 = 1 << 6;
const BABBLE: u32 = 1 << 4;
const BUFFER_ERROR: u32 = 1 << 5;
const TRANSACTION_ERROR: u32 = 1 << 3;
/// Il dispositivo potrebbe non essere pronto a ricevere: lo ricorda la coda.
const PING: u32 = 1;
const TOGGLE: u32 = 1 << 31;
const ATTEMPTS: u32 = 3 << 10;
const OUT: u32 = 0;
const IN: u32 = 1 << 8;
const SETUP: u32 = 2 << 8;

/// Coda di un canale.
#[derive(Debug)]
pub struct EhciQueue {
    memory: Registers,
    pub(crate) address: u32,
    transfer: Transfer,
    /// Posto tra i canali del dispositivo.
    place: u8,
}

impl EhciQueue {
    pub(crate) fn next(&self) -> u32 {
        next_of(&self.memory)
    }

    pub(crate) fn set_next(&self, next: u32) {
        set_next_of(&self.memory, next);
    }

    fn write_part(&self, part: usize, offset: usize, value: u32) {
        self.memory.write(PARTS + part * PART + offset, value);
    }

    fn part_state(&self, part: usize) -> u32 {
        self.memory.read(PARTS + part * PART + 8)
    }

    fn part_address(&self, part: usize) -> u32 {
        self.address + (PARTS + part * PART) as u32
    }
}

impl Queue for EhciQueue {
    const LENGTH: usize = LENGTH;
    const PART: u32 = PART_BYTES;
    const PARTS: usize = STOP;

    fn new(
        (memory, address): (Registers, u32),
        place: u8,
        channel: &nova_xhci::Channel,
        target: &Target,
        order: usize,
    ) -> Self {
        let created = Self {
            memory,
            address,
            transfer: channel.transfer,
            place,
        };
        for word in 0..LENGTH / 4 {
            memory.write(4 * word, 0_u32);
        }
        for part in 0..=STOP {
            created.write_part(part, 0, NONE);
            created.write_part(part, 4, NONE);
        }
        memory.write(NEXT, NONE);
        memory.write(FIRST_WORK, NONE);
        memory.write(OTHER_WORK, NONE);
        created.describe(target, channel.packet);
        let is_fast = target.speed == Speed::High;
        // Ogni quanti microintervalli, tra gli otto di un millisecondo.
        let start = match (channel.transfer, channel.interval) {
            (Transfer::Interrupt, 0) if is_fast => 0xff,
            (Transfer::Interrupt, 1) if is_fast => 0x55,
            (Transfer::Interrupt, 2) if is_fast => 0x11,
            (Transfer::Interrupt, _) => 1 << (order % 3),
            _ => 0,
        };
        // Il concentratore risponde da due a quattro microintervalli dopo.
        let is_translated = channel.transfer == Transfer::Interrupt && !is_fast;
        let end = if is_translated {
            0x1c << (order % 3)
        } else {
            0
        };
        let packets = if is_fast {
            u32::from(channel.burst.min(2)) + 1
        } else {
            1
        };
        let (hub, port) = target.translator;
        let times: u32 = start
            | end << 8
            | u32::from(hub & 0x7f) << 16
            | u32::from(port & 0x7f) << 23
            | packets << 30;
        memory.write(TIMES, times);
        created
    }

    fn describe(&self, target: &Target, packet: u16) {
        let is_control = self.transfer == Transfer::Control;
        let speed = match target.speed {
            Speed::Full => 0,
            Speed::Low => 1,
            _ => 2,
        };
        // Le richieste di controllo indicano da sé l'alternanza dei pacchetti.
        let own_toggle = u32::from(is_control) << 14;
        let is_slow_control = u32::from(is_control && target.speed != Speed::High) << 27;
        let value = u32::from(target.address)
            | u32::from(self.place / 2) << 8
            | speed << 12
            | own_toggle
            | u32::from(packet & 0x7ff) << 16
            | is_slow_control;
        self.memory.write(DEVICE, value);
    }

    fn submit(&self, parts: &[Part]) {
        for (index, part) in parts.iter().enumerate() {
            let is_last = index + 1 == parts.len();
            let next = if is_last {
                NONE
            } else {
                self.part_address(index + 1)
            };
            // Se i dati sono meno del previsto resta solo la conferma, oppure niente.
            let short = match self.transfer {
                Transfer::Control => next,
                _ => self.part_address(STOP),
            };
            self.write_part(index, 0, next);
            self.write_part(index, 4, short);
            self.write_part(index, 12, part.address);
            for page in 1..5 {
                let address = (part.address & !0xfff).wrapping_add(page * 4096);
                self.write_part(index, 12 + 4 * page as usize, address);
            }
        }
        // Le parti non sono ancora attive: il controller può leggere la coda a metà della modifica senza conseguenze.
        self.memory.write(FIRST_WORK, self.part_address(0));
        self.memory.write(OTHER_WORK, NONE);
        fence(Ordering::SeqCst);
        let state: u32 = self.memory.read(STATE);
        self.memory.write(STATE, state & (TOGGLE | PING));
        fence(Ordering::SeqCst);
        // La prima per ultima, perché il controller cominci quando tutto è pronto.
        for (index, part) in parts.iter().enumerate().rev() {
            let kind = match part.kind {
                Kind::Setup => SETUP,
                Kind::Out => OUT,
                Kind::In => IN,
            };
            let toggle = if part.toggle == Toggle::Second {
                TOGGLE
            } else {
                0
            };
            let state = toggle | part.length << 16 | ATTEMPTS | kind;
            self.write_part(index, 8, state | ACTIVE);
            fence(Ordering::SeqCst);
        }
    }

    fn poll(&self, count: usize) -> Option<Report> {
        let mut report = Report {
            left: [0; MAX_PARTS],
            failure: None,
        };
        let mut is_short = false;
        for index in 0..count {
            let state = self.part_state(index);
            let rest = state >> 16 & 0x7fff;
            report.left[index] = rest;
            // Dopo un errore, o dati più brevi del previsto, le altre parti non partono.
            if report.failure.is_some() || is_short && self.transfer != Transfer::Control {
                continue;
            }
            if state & ACTIVE != 0 {
                return None;
            }
            fence(Ordering::Acquire);
            // Il valore definitivo.
            let state = self.part_state(index);
            report.left[index] = state >> 16 & 0x7fff;
            if state & HALTED != 0 {
                report.failure = Some((index, outcome(state)));
            }
            is_short |= report.left[index] != 0;
        }
        // Nessuna parte resta attiva: il controller non deve ricominciare da lì.
        for index in 0..count {
            self.write_part(index, 8, 0);
        }
        Some(report)
    }

    fn restart(&self) {
        self.memory.write(FIRST_WORK, NONE);
        self.memory.write(OTHER_WORK, NONE);
        fence(Ordering::SeqCst);
        self.memory.write(STATE, 0_u32);
    }
}

fn outcome(state: u32) -> Outcome {
    // Codici della specifica xHCI.
    if state & BABBLE != 0 {
        Outcome::Failed(3)
    } else if state & BUFFER_ERROR != 0 {
        Outcome::Failed(2)
    } else if state & TRANSACTION_ERROR != 0 && state & ATTEMPTS == 0 {
        Outcome::Failed(4)
    } else {
        Outcome::Stalled
    }
}

/// Scrive una coda che non esegue mai niente, e a cui si collegano le altre.
pub(crate) fn write_anchor(memory: &Registers, next: u32, is_periodic: bool) {
    const FIRST: u32 = 1 << 15;
    let fields = [
        (NEXT, next),
        (
            DEVICE,
            if is_periodic {
                2 << 12
            } else {
                FIRST | 2 << 12
            },
        ),
        (TIMES, 1 << 30 | u32::from(is_periodic)),
        (FIRST_WORK, NONE),
        (OTHER_WORK, NONE),
        (STATE, HALTED),
    ];
    for (offset, value) in fields {
        memory.write(offset, value);
    }
}

pub(crate) fn next_of(memory: &Registers) -> u32 {
    memory.read(NEXT)
}

pub(crate) fn set_next_of(memory: &Registers, next: u32) {
    memory.write(NEXT, next);
}

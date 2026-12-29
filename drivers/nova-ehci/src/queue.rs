//! Un canale di un dispositivo: la sua coda per il controller (`QH`) e i trasferimenti che contiene (`qTD`).

use core::mem;
use core::sync::atomic::{Ordering, fence};

use nova_registers::Registers;
use nova_usb::Transfer;
use nova_xhci::{Outcome, Reader, Speed, Task};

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
const MAX_PARTS: usize = 5;
/// Trasferimento mai attivo: ci si arriva quando i dati sono meno del previsto.
const STOP: usize = MAX_PARTS;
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

/// Dispositivo a cui appartiene un canale.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Target {
    /// Indirizzo nel bus.
    pub(crate) address: u8,
    pub(crate) speed: Speed,
    /// Indirizzo e porta del concentratore veloce che traduce.
    pub(crate) translator: (u8, u8),
}

/// Trasferimento da eseguire, diviso in parti.
struct Part {
    address: u64,
    length: u32,
    kind: u32,
    /// Lavoro a cui appartiene.
    work: usize,
}

/// Canale di un dispositivo.
#[derive(Debug)]
pub struct Channel {
    pub(crate) slot: u8,
    /// Posto tra i canali del dispositivo.
    pub(crate) place: u8,
    pub(crate) transfer: Transfer,
    memory: Registers,
    pub(crate) address: u32,
    pub(crate) reader: Reader,
    /// Lavori in corso, con il loro indirizzo.
    works: [u64; 3],
    /// Lavoro di ogni parte.
    parts: [u8; MAX_PARTS],
    count: usize,
    /// Fermo per un errore.
    pub(crate) is_halted: bool,
    /// Coda del driver, mentre se ne usa un'altra.
    own_reader: Option<Reader>,
}

/// Esito dei lavori in corso: indirizzo, esito e byte non trasferiti. Il primo c'è solo per una richiesta con dati.
pub(crate) type Results = [Option<(u64, Outcome, u32)>; 2];

impl Channel {
    /// `memory` è azzerata e lunga [`LENGTH`]. `delay` distribuisce i canali periodici.
    pub(crate) fn new(
        slot: u8,
        place: u8,
        (memory, address): (Registers, u32),
        reader: Reader,
        channel: &nova_xhci::Channel,
        target: &Target,
        delay: usize,
    ) -> Self {
        let created = Self {
            slot,
            place,
            transfer: channel.transfer,
            memory,
            address,
            reader,
            works: [0; 3],
            parts: [0; MAX_PARTS],
            count: 0,
            is_halted: false,
            own_reader: None,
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
            (Transfer::Interrupt, _) => 1 << (delay % 3),
            _ => 0,
        };
        // Il concentratore risponde da due a quattro microintervalli dopo.
        let is_translated = channel.transfer == Transfer::Interrupt && !is_fast;
        let end = if is_translated {
            0x1c << (delay % 3)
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

    /// Cambia il dispositivo e la dimensione dei pacchetti, mentre non ci sono lavori in corso.
    pub(crate) fn describe(&self, target: &Target, packet: u16) {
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

    pub(crate) fn next(&self) -> u32 {
        self.memory.read(NEXT)
    }

    pub(crate) fn set_next(&self, next: u32) {
        self.memory.write(NEXT, next);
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

    pub(crate) fn is_busy(&self) -> bool {
        self.count != 0
    }

    /// Affida al controller i prossimi lavori, se ce ne sono e se i precedenti sono finiti. Falso se non sono validi.
    pub(crate) fn start(&mut self) -> bool {
        if self.is_busy() || self.is_halted {
            return true;
        }
        let mut works = [0; 3];
        let mut parts: [Option<Part>; MAX_PARTS] = [const { None }; MAX_PARTS];
        let mut count = 0;
        if self.transfer == Transfer::Control {
            let mut reader = self.reader;
            for index in 0..works.len() {
                let Some((address, work)) = reader.next() else {
                    return true;
                };
                works[index] = address;
                let (part, is_last) = match Task::from(work) {
                    // La richiesta è contenuta nel lavoro stesso.
                    Task::Setup(_) if index == 0 => ((address, 8, SETUP), false),
                    Task::Data {
                        address,
                        length,
                        is_read,
                    } if index == 1 && length <= PART_BYTES => {
                        ((address, length, if is_read { IN } else { OUT }), false)
                    }
                    Task::Status { is_read } if index != 0 => {
                        ((0, 0, if is_read { IN } else { OUT }), true)
                    }
                    _ => return false,
                };
                let (address, length, kind) = part;
                // La richiesta comincia l'alternanza, dati e conferma partono dal secondo valore.
                let toggle = if index == 0 { 0 } else { TOGGLE };
                parts[index] = Some(Part {
                    address,
                    length,
                    kind: kind | toggle,
                    work: index,
                });
                count = index + 1;
                if is_last {
                    self.reader = reader;
                    break;
                }
            }
            if self.reader.position() != reader.position() {
                return false;
            }
        } else {
            let Some((position, work)) = self.reader.next() else {
                return true;
            };
            works[0] = position;
            let Task::Transfer { address, length } = Task::from(work) else {
                return false;
            };
            let kind = if self.place % 2 == 1 { IN } else { OUT };
            let mut done = 0;
            // Anche un trasferimento vuoto invia un pacchetto.
            while count == 0 || done < length {
                let Some(place) = parts.get_mut(count) else {
                    return false;
                };
                let part = (length - done).min(PART_BYTES);
                *place = Some(Part {
                    address: address + u64::from(done),
                    length: part,
                    kind,
                    work: 0,
                });
                (count, done) = (count + 1, done + part);
            }
        }
        // Il controller usa solo indirizzi di 32 bit.
        let is_reachable = |part: &Part| part.address + u64::from(part.length) <= 1 << 32;
        if !parts.iter().flatten().all(is_reachable) {
            return false;
        }
        self.works = works;
        self.submit(&parts, count);
        true
    }

    fn submit(&mut self, parts: &[Option<Part>; MAX_PARTS], count: usize) {
        for (index, part) in parts.iter().flatten().enumerate() {
            let is_last = index + 1 == count;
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
            let start = part.address as u32;
            self.write_part(index, 12, start);
            for page in 1..5 {
                let address = (start & !0xfff).wrapping_add(page * 4096);
                self.write_part(index, 12 + 4 * page as usize, address);
            }
            self.parts[index] = part.work as u8;
        }
        // Le parti non sono ancora attive: il controller può leggere la coda a metà della modifica senza conseguenze.
        self.memory.write(FIRST_WORK, self.part_address(0));
        self.memory.write(OTHER_WORK, NONE);
        fence(Ordering::SeqCst);
        let state: u32 = self.memory.read(STATE);
        self.memory.write(STATE, state & (TOGGLE | PING));
        fence(Ordering::SeqCst);
        for (index, part) in parts.iter().enumerate().rev() {
            let Some(part) = part else {
                continue;
            };
            // La prima per ultima, perché il controller cominci quando tutto è pronto.
            let state = part.kind & TOGGLE | part.length << 16 | ATTEMPTS | part.kind & (3 << 8);
            self.write_part(index, 8, state | ACTIVE);
            fence(Ordering::SeqCst);
        }
        self.count = count;
    }

    /// Esegue i lavori di un'altra coda, che non riguarda il driver. L'esito si ottiene con [`Self::take_private`].
    pub(crate) fn start_private(&mut self, reader: Reader) -> bool {
        self.own_reader = Some(mem::replace(&mut self.reader, reader));
        self.start() && self.is_busy()
    }

    pub(crate) fn take_private(&mut self) -> Option<Results> {
        let results = self.poll()?;
        if let Some(reader) = self.own_reader.take() {
            self.reader = reader;
        }
        Some(results)
    }

    /// Controlla se i lavori in corso sono finiti.
    pub(crate) fn finish(&mut self) -> Option<Results> {
        if self.own_reader.is_some() {
            return None;
        }
        self.poll()
    }

    fn poll(&mut self) -> Option<Results> {
        if !self.is_busy() {
            return None;
        }
        // Byte rimasti in ogni lavoro.
        let mut left = [0_u32; 3];
        let mut failure = None;
        let mut is_short = false;
        for index in 0..self.count {
            let state = self.part_state(index);
            let work = usize::from(self.parts[index]);
            let rest = state >> 16 & 0x7fff;
            if is_short && self.transfer != Transfer::Control {
                // Non è mai partita.
                left[work] += rest;
                continue;
            }
            if state & ACTIVE != 0 {
                return None;
            }
            fence(Ordering::Acquire);
            left[work] += rest;
            if state & HALTED != 0 {
                failure = Some((work, outcome(state)));
                for later in index + 1..self.count {
                    left[usize::from(self.parts[later])] += self.part_state(later) >> 16 & 0x7fff;
                }
                break;
            }
            is_short |= rest != 0;
        }
        let last = usize::from(self.parts[self.count - 1]);
        // Nessuna parte resta attiva: il controller non deve ricominciare da lì.
        for index in 0..self.count {
            self.write_part(index, 8, 0);
        }
        self.count = 0;
        if let Some((work, outcome)) = failure {
            self.is_halted = true;
            return Some([None, Some((self.works[work], outcome, left[work]))]);
        }
        let done = |work: usize| Some((self.works[work], Outcome::Done, left[work]));
        Some([(last == 2).then(|| done(1)).flatten(), done(last)])
    }

    /// Riprende da capo dopo un errore: anche il dispositivo ricomincia l'alternanza dei pacchetti.
    pub(crate) fn restart(&mut self, position: u64) -> bool {
        if self.is_busy() || !self.reader.move_to(position) {
            return false;
        }
        self.memory.write(FIRST_WORK, NONE);
        self.memory.write(OTHER_WORK, NONE);
        fence(Ordering::SeqCst);
        self.memory.write(STATE, 0_u32);
        self.is_halted = false;
        true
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

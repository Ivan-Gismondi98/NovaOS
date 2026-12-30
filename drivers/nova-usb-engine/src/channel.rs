use core::mem;

use nova_usb::Transfer;
use nova_xhci::{Outcome, Reader, Task};

use crate::{Kind, MAX_PARTS, Part, Queue, Toggle};

/// Canale di un dispositivo.
#[derive(Debug)]
pub struct Channel<Q> {
    pub(crate) slot: u8,
    /// Posto tra i canali del dispositivo.
    pub(crate) place: u8,
    pub(crate) transfer: Transfer,
    pub(crate) reader: Reader,
    pub queue: Q,
    /// Lavori in corso, con il loro indirizzo.
    works: [u64; 3],
    /// Parti in corso.
    count: usize,
    /// Fermo per un errore.
    pub(crate) is_halted: bool,
    /// Coda del driver, mentre se ne usa un'altra.
    own_reader: Option<Reader>,
}

/// Esito dei lavori in corso: indirizzo, esito e byte non trasferiti. Il primo c'è solo per una richiesta con dati.
pub(crate) type Results = [Option<(u64, Outcome, u32)>; 2];

/// Parti di un lavoro ancora da affidare.
struct Parts {
    list: [Part; MAX_PARTS],
    count: usize,
    limit: usize,
}

impl Parts {
    /// Falso se il lavoro è troppo lungo o fuori dalla memoria raggiungibile.
    fn add(&mut self, address: u64, length: u32, most: u32, kind: Kind, toggle: Toggle) -> bool {
        // Questi controller usano solo indirizzi di 32 bit.
        if address + u64::from(length) > 1 << 32 {
            return false;
        }
        let mut done = 0;
        // Anche un trasferimento vuoto invia un pacchetto.
        loop {
            if self.count == self.limit {
                return false;
            }
            let part = (length - done).min(most);
            self.list[self.count] = Part {
                address: (address + u64::from(done)) as u32,
                length: part,
                kind,
                toggle,
            };
            (self.count, done) = (self.count + 1, done + part);
            if done == length {
                return true;
            }
        }
    }
}

impl<Q: Queue> Channel<Q> {
    pub(crate) fn new(slot: u8, place: u8, transfer: Transfer, reader: Reader, queue: Q) -> Self {
        Self {
            slot,
            place,
            transfer,
            reader,
            queue,
            works: [0; 3],
            count: 0,
            is_halted: false,
            own_reader: None,
        }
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
        let mut parts = Parts {
            list: [Part::EMPTY; MAX_PARTS],
            count: 0,
            limit: Q::PARTS.min(MAX_PARTS),
        };
        let direction = |is_read| if is_read { Kind::In } else { Kind::Out };
        let mut reader = self.reader;
        if self.transfer == Transfer::Control {
            let mut is_complete = false;
            for (index, place) in works.iter_mut().enumerate() {
                let Some((address, work)) = reader.next() else {
                    return true;
                };
                *place = address;
                let is_valid = match Task::from(work) {
                    // La richiesta è contenuta nel lavoro stesso.
                    Task::Setup(_) if index == 0 => {
                        parts.add(address, 8, Q::PART, Kind::Setup, Toggle::First)
                    }
                    // Una parte sola: dati più brevi del previsto non devono fermare la conferma.
                    Task::Data {
                        address,
                        length,
                        is_read,
                    } if index == 1 && length <= Q::PART => {
                        let kind = direction(is_read);
                        parts.add(address, length, Q::PART, kind, Toggle::Second)
                    }
                    Task::Status { is_read } if index != 0 => {
                        is_complete = true;
                        parts.add(0, 0, Q::PART, direction(is_read), Toggle::Second)
                    }
                    _ => false,
                };
                if !is_valid {
                    return false;
                }
                if is_complete {
                    break;
                }
            }
            if !is_complete {
                return false;
            }
        } else {
            let Some((position, work)) = reader.next() else {
                return true;
            };
            works[0] = position;
            let Task::Transfer { address, length } = Task::from(work) else {
                return false;
            };
            let kind = direction(self.place % 2 == 1);
            if !parts.add(address, length, Q::PART, kind, Toggle::Next) {
                return false;
            }
        }
        (self.reader, self.works, self.count) = (reader, works, parts.count);
        self.queue.submit(&parts.list[..parts.count]);
        true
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

    /// Lavoro a cui appartiene una parte.
    fn work_of(&self, part: usize) -> usize {
        // Ogni lavoro di una richiesta di controllo è una parte sola.
        if self.transfer == Transfer::Control {
            part
        } else {
            0
        }
    }

    fn poll(&mut self) -> Option<Results> {
        if !self.is_busy() {
            return None;
        }
        let report = self.queue.poll(self.count)?;
        let mut left = [0; 3];
        for (part, rest) in report.left[..self.count].iter().enumerate() {
            left[self.work_of(part)] += rest;
        }
        let last = self.work_of(self.count - 1);
        self.count = 0;
        if let Some((part, outcome)) = report.failure {
            self.is_halted = true;
            let work = self.work_of(part);
            return Some([None, Some((self.works[work], outcome, left[work]))]);
        }
        let done = |work: usize| Some((self.works[work], Outcome::Done, left[work]));
        Some([(last == 2).then(|| done(1)).flatten(), done(last)])
    }

    /// Riprende da capo dopo un errore.
    pub(crate) fn restart(&mut self, position: u64) -> bool {
        if self.is_busy() || !self.reader.move_to(position) {
            return false;
        }
        self.queue.restart();
        self.is_halted = false;
        true
    }
}

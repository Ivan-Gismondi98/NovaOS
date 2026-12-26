//! Memoria condivisa di una connessione o di una porta UDP: una fila di byte per direzione, lo stato scritto dal servizio
//! e le richieste scritte dal programma.
//!
//! Valgono le stesse cautele delle schede di rete: ciascuna parte tiene in memoria privata la propria
//! posizione e controlla quella dell'altra.
//!
//! Un segnale serve solo a chi potrebbe essersi fermato: chi invia attende quando la fila è piena, chi
//! riceve quando è vuota. Ciascuna parte scrive la propria posizione e poi rilegge quella dell'altra; la
//! barriera in mezzo garantisce che almeno una delle due veda la novità.

use core::mem;
use core::sync::atomic::{Ordering, fence};

pub use nova_ethernet::{Broken, Memory};

/// Byte di ogni fila. Potenza di due, così i contatori possono ripartire da zero.
pub const CAPACITY: u32 = 32 * 1024;
const STATE: usize = 256;
const WISHES: usize = 320;
const PROMPT: usize = 324;
const CALLS: usize = 328;
const CONTENT: usize = 4096;
/// Byte della memoria di una connessione.
pub const LENGTH: usize = CONTENT + 2 * CAPACITY as usize;

/// Stato di una connessione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum State {
    Connecting = 0,
    Open = 1,
    /// L'altra parte non invierà altro: restano da leggere i dati già arrivati.
    Ended = 2,
    /// Conclusa in entrambe le direzioni: restano da leggere i dati già arrivati.
    Finished = 3,
    /// Interrotta. Se non è mai stata aperta, l'altra parte ha rifiutato o non ha risposto.
    Closed = 4,
}

pub fn set_state(memory: &impl Memory, state: State) {
    memory.store(STATE, state as u32);
}

pub fn state(memory: &impl Memory) -> Result<State, Broken> {
    let all = [
        State::Connecting,
        State::Open,
        State::Ended,
        State::Finished,
        State::Closed,
    ];
    let value = memory.load(STATE);
    all.into_iter()
        .find(|state| *state as u32 == value)
        .ok_or(Broken)
}

/// Ciò che il programma vuole dalla connessione.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Wish {
    Use = 0,
    /// Non invierà altro, ma vuole ancora ricevere.
    Finish = 1,
    /// Non la usa più: il servizio invia i dati rimasti e la chiude.
    Close = 2,
}

pub fn set_wish(memory: &impl Memory, wish: Wish) {
    memory.store(WISHES, wish as u32);
}

pub fn wish(memory: &impl Memory) -> Result<Wish, Broken> {
    let all = [Wish::Use, Wish::Finish, Wish::Close];
    let value = memory.load(WISHES);
    all.into_iter()
        .find(|wish| *wish as u32 == value)
        .ok_or(Broken)
}

/// Con `true` i dati partono subito, anche se pochi, senza attendere la conferma dei precedenti.
pub fn set_prompt(memory: &impl Memory, is_prompt: bool) {
    memory.store(PROMPT, is_prompt.into());
}

pub fn is_prompt(memory: &impl Memory) -> Result<bool, Broken> {
    match memory.load(PROMPT) {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(Broken),
    }
}

/// Numero di volte in cui il programma ha chiesto al servizio di svegliarlo, per fermare un proprio
/// thread in attesa.
pub fn set_calls(memory: &impl Memory, count: u32) {
    memory.store(CALLS, count);
}

pub fn calls(memory: &impl Memory) -> u32 {
    memory.load(CALLS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Dal programma alla rete.
    Outgoing,
    /// Dalla rete al programma.
    Incoming,
}

impl Direction {
    fn produced(self) -> usize {
        self as usize * 128
    }

    fn consumed(self) -> usize {
        self.produced() + 64
    }

    /// Divide `length` byte a partire da un contatore nei due tratti contigui che li contengono:
    /// posizione nella memoria e lunghezza.
    fn parts(self, counter: u32, length: usize) -> [(usize, usize); 2] {
        let start = CONTENT + self as usize * CAPACITY as usize;
        let offset = (counter % CAPACITY) as usize;
        let first = length.min(CAPACITY as usize - offset);
        [(start + offset, first), (start, length - first)]
    }
}

/// Aggiunge byte a una fila mai usata prima.
#[derive(Debug)]
pub struct Sender {
    direction: Direction,
    produced: u32,
    signal: bool,
}

impl Sender {
    #[must_use]
    pub fn new(direction: Direction) -> Self {
        Self {
            direction,
            produced: 0,
            signal: false,
        }
    }

    /// Byte che si possono aggiungere.
    pub fn room(&self, memory: &impl Memory) -> Result<usize, Broken> {
        fence(Ordering::SeqCst);
        let consumed = memory.load(self.direction.consumed());
        let waiting = self.produced.wrapping_sub(consumed);
        let room = CAPACITY.checked_sub(waiting).ok_or(Broken)?;
        Ok(room as usize)
    }

    /// Aggiunge i byte per cui c'è posto e ne restituisce il numero.
    pub fn push(&mut self, memory: &impl Memory, data: &[u8]) -> Result<usize, Broken> {
        let count = self.room(memory)?.min(data.len());
        let [first, second] = self.direction.parts(self.produced, count);
        memory.write(first.0, &data[..first.1]);
        memory.write(second.0, &data[first.1..count]);
        let before = self.produced;
        self.produced = before.wrapping_add(count as u32);
        memory.store(self.direction.produced(), self.produced);
        fence(Ordering::SeqCst);
        // La fila era vuota.
        self.signal |= count > 0 && memory.load(self.direction.consumed()) == before;
        Ok(count)
    }

    /// Vero se dall'ultima chiamata l'altra parte può essersi fermata e va svegliata.
    pub fn take_signal(&mut self) -> bool {
        mem::take(&mut self.signal)
    }
}

/// Legge i byte di una fila mai usata prima.
#[derive(Debug)]
pub struct Receiver {
    direction: Direction,
    consumed: u32,
    /// Posto di cui l'altra parte può aver bisogno per continuare.
    needed: u32,
    signal: bool,
}

impl Receiver {
    #[must_use]
    pub fn new(direction: Direction) -> Self {
        Self::with_blocks(direction, 1)
    }

    /// Per una fila in cui l'altra parte aggiunge fino a `needed` byte tutti insieme, o nessuno.
    pub(crate) fn with_blocks(direction: Direction, needed: u32) -> Self {
        Self {
            direction,
            consumed: 0,
            needed,
            signal: false,
        }
    }

    /// Copia i prossimi byte, che restano nella fila fino a [`Self::advance`]. Ne restituisce il
    /// numero.
    pub fn peek(&self, memory: &impl Memory, target: &mut [u8]) -> Result<usize, Broken> {
        fence(Ordering::SeqCst);
        let produced = memory.load(self.direction.produced());
        let waiting = produced.wrapping_sub(self.consumed);
        if waiting > CAPACITY {
            return Err(Broken);
        }
        let count = (waiting as usize).min(target.len());
        let [first, second] = self.direction.parts(self.consumed, count);
        memory.read(first.0, &mut target[..first.1]);
        memory.read(second.0, &mut target[first.1..count]);
        Ok(count)
    }

    /// Libera i primi `count` byte, al massimo quelli restituiti da [`Self::peek`].
    pub fn advance(&mut self, memory: &impl Memory, count: usize) {
        let before = self.consumed;
        self.consumed = before.wrapping_add(count as u32);
        memory.store(self.direction.consumed(), self.consumed);
        fence(Ordering::SeqCst);
        // La fila era troppo piena.
        let produced = memory.load(self.direction.produced());
        self.signal |= count > 0 && produced.wrapping_sub(before) > CAPACITY - self.needed;
    }

    /// Come [`Sender::take_signal`].
    pub fn take_signal(&mut self) -> bool {
        mem::take(&mut self.signal)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    extern crate std;

    use core::cell::RefCell;
    use std::vec;
    use std::vec::Vec;

    use super::*;

    pub(crate) struct Shared(RefCell<Vec<u8>>);

    impl Memory for Shared {
        fn load(&self, offset: usize) -> u32 {
            let mut value = [0; 4];
            self.read(offset, &mut value);
            u32::from_le_bytes(value)
        }

        fn store(&self, offset: usize, value: u32) {
            self.write(offset, &value.to_le_bytes());
        }

        fn read(&self, offset: usize, target: &mut [u8]) {
            target.copy_from_slice(&self.0.borrow()[offset..offset + target.len()]);
        }

        fn write(&self, offset: usize, source: &[u8]) {
            self.0.borrow_mut()[offset..offset + source.len()].copy_from_slice(source);
        }
    }

    pub(crate) fn shared() -> Shared {
        Shared(RefCell::new(vec![0; LENGTH]))
    }

    #[test]
    fn bytes_arrive_in_order_in_both_directions() {
        let memory = shared();
        let directions = [Direction::Outgoing, Direction::Incoming];
        // I contatori superano il valore massimo durante la prova.
        let start = u32::MAX - 100_000;
        for direction in directions {
            memory.store(direction.produced(), start);
            memory.store(direction.consumed(), start);
        }
        let mut sides = directions.map(|direction| {
            let produced = start;
            let consumed = start;
            let sender = Sender {
                direction,
                produced,
                signal: false,
            };
            let receiver = Receiver {
                direction,
                consumed,
                needed: 1,
                signal: false,
            };
            (sender, receiver, 0_usize, 0_usize)
        });
        let content = |index: usize, side: usize| (index * 7 + index / 251 + side) as u8;
        let mut target = vec![0; 9000];
        for round in 0..200 {
            for (side, (sender, receiver, sent, received)) in sides.iter_mut().enumerate() {
                let data: Vec<u8> = (0..(round * 397) % 20_000)
                    .map(|index| content(*sent + index, side))
                    .collect();
                *sent += sender.push(&memory, &data).unwrap();
                let count = receiver.peek(&memory, &mut target).unwrap();
                for (index, byte) in target[..count].iter().enumerate() {
                    assert_eq!(*byte, content(*received + index, side));
                }
                // Solo una parte: il resto si rilegge.
                let used = count - count / 3;
                receiver.advance(&memory, used);
                *received += used;
            }
        }
        assert!(sides.iter().all(|side| side.3 > 200_000));
    }

    #[test]
    fn full_rings_accept_nothing() {
        let memory = shared();
        let mut sender = Sender::new(Direction::Outgoing);
        let data = vec![1; CAPACITY as usize + 10];
        assert_eq!(sender.push(&memory, &data), Ok(CAPACITY as usize));
        assert_eq!(sender.push(&memory, &data), Ok(0));
        let mut receiver = Receiver::new(Direction::Outgoing);
        assert_eq!(receiver.peek(&memory, &mut [0; 10]), Ok(10));
        receiver.advance(&memory, 10);
        assert_eq!(sender.room(&memory), Ok(10));
    }

    #[test]
    fn only_a_side_that_may_wait_is_signaled() {
        let memory = shared();
        let mut sender = Sender::new(Direction::Outgoing);
        let mut receiver = Receiver::new(Direction::Outgoing);
        let data = vec![1; CAPACITY as usize];
        assert!(!sender.take_signal());
        sender.push(&memory, &data[..10]).unwrap();
        assert!(sender.take_signal(), "era vuota");
        assert!(!sender.take_signal());
        sender.push(&memory, &data[..10]).unwrap();
        assert!(!sender.take_signal(), "c'erano già dati");
        receiver.advance(&memory, 15);
        assert!(!receiver.take_signal(), "c'era posto");
        sender.push(&memory, &data).unwrap();
        receiver.advance(&memory, 1);
        assert!(receiver.take_signal(), "era piena");
        receiver.advance(&memory, CAPACITY as usize - 1);
        assert!(!receiver.take_signal());
        sender.push(&memory, &data[..1]).unwrap();
        assert!(sender.take_signal(), "di nuovo vuota");
    }

    /// Due thread che si fermano solo quando il protocollo lo permette non si bloccano mai.
    #[test]
    fn no_signal_is_lost() {
        use std::sync::atomic::{AtomicU8, AtomicU32};
        use std::sync::{Arc, mpsc};
        use std::thread;
        use std::time::Duration;

        #[derive(Clone)]
        struct Common(Arc<Vec<AtomicU8>>, Arc<[AtomicU32; 512]>);
        impl Memory for Common {
            fn load(&self, offset: usize) -> u32 {
                self.1[offset / 4].load(Ordering::Acquire)
            }
            fn store(&self, offset: usize, value: u32) {
                self.1[offset / 4].store(value, Ordering::Release);
            }
            fn read(&self, offset: usize, target: &mut [u8]) {
                for (byte, value) in target.iter_mut().zip(&self.0[offset..]) {
                    *byte = value.load(Ordering::Relaxed);
                }
            }
            fn write(&self, offset: usize, source: &[u8]) {
                for (byte, value) in source.iter().zip(&self.0[offset..]) {
                    value.store(*byte, Ordering::Relaxed);
                }
            }
        }
        const TOTAL: usize = 20_000_000;
        const LIMIT: Duration = Duration::from_secs(20);
        let bytes = (0..LENGTH).map(|_| AtomicU8::new(0)).collect();
        let counters = core::array::from_fn(|_| AtomicU32::new(0));
        let memory = Common(Arc::new(bytes), Arc::new(counters));
        let (wake_sender, room) = mpsc::channel();
        let (wake_receiver, data) = mpsc::channel();
        let other = memory.clone();
        let producer = thread::spawn(move || {
            let mut sender = Sender::new(Direction::Outgoing);
            let mut sent = 0;
            let mut block = [0; 1500];
            while sent < TOTAL {
                let length = (1 + sent % 1499).min(TOTAL - sent);
                for (index, byte) in block[..length].iter_mut().enumerate() {
                    *byte = ((sent + index) % 251) as u8;
                }
                let count = sender.push(&other, &block[..length]).unwrap();
                sent += count;
                if sender.take_signal() {
                    let _ = wake_receiver.send(());
                }
                if count == 0 {
                    room.recv_timeout(LIMIT).expect("nessuno segnala il posto");
                }
            }
        });
        let mut receiver = Receiver::new(Direction::Outgoing);
        let mut received = 0;
        let mut block = [0; 1700];
        while received < TOTAL {
            let count = receiver.peek(&memory, &mut block).unwrap();
            if count == 0 {
                data.recv_timeout(LIMIT).expect("nessuno segnala i dati");
                continue;
            }
            for byte in &block[..count] {
                assert_eq!(usize::from(*byte), received % 251);
                received += 1;
            }
            receiver.advance(&memory, count);
            if receiver.take_signal() {
                let _ = wake_sender.send(());
            }
        }
        producer.join().unwrap();
    }

    #[test]
    fn wrong_values_are_refused() {
        let memory = shared();
        memory.store(Direction::Outgoing.produced(), CAPACITY + 1);
        memory.store(Direction::Incoming.consumed(), 1);
        memory.store(STATE, 5);
        memory.store(WISHES, 3);
        memory.store(PROMPT, 2);
        let receiver = Receiver::new(Direction::Outgoing);
        assert_eq!(receiver.peek(&memory, &mut [0; 10]), Err(Broken));
        let mut sender = Sender::new(Direction::Incoming);
        assert_eq!(sender.push(&memory, &[1]), Err(Broken));
        assert_eq!(state(&memory), Err(Broken));
        assert_eq!(wish(&memory), Err(Broken));
        assert_eq!(is_prompt(&memory), Err(Broken));
    }

    #[test]
    fn states_and_wishes_survive_the_round_trip() {
        let memory = shared();
        for value in [State::Closed, State::Finished, State::Ended, State::Open] {
            set_state(&memory, value);
            assert_eq!(state(&memory), Ok(value));
        }
        for value in [Wish::Close, Wish::Finish, Wish::Use] {
            set_wish(&memory, value);
            assert_eq!(wish(&memory), Ok(value));
        }
        for value in [true, false] {
            set_prompt(&memory, value);
            assert_eq!(is_prompt(&memory), Ok(value));
        }
        set_calls(&memory, 7);
        assert_eq!((calls(&memory), wish(&memory)), (7, Ok(Wish::Use)));
    }
}

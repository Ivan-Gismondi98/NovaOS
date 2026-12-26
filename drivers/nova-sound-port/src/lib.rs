//! Porta di una scheda audio: dal lato del driver, che la crea, e da quello del client.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_rt::ipc::{Channel, Event, Handle, Message, Received};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CallError, MAX_HANDLES, Rights};
use nova_sound::{
    Broken, Consumer, DESCRIBE, Description, Direction, Memory, OPEN, PERIOD_LENGTH, PORT_LENGTH,
    PROTOCOL, Period, Producer, decode, encode, reply,
};

/// Un driver bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

struct Shared(Mapping);

impl Memory for Shared {
    fn load(&self, offset: usize) -> u32 {
        self.0.load(offset)
    }

    fn store(&self, offset: usize, value: u32) {
        self.0.store(offset, value);
    }

    fn read(&self, offset: usize, target: &mut [u8]) {
        self.0.read(offset, target);
    }

    fn write(&self, offset: usize, source: &[u8]) {
        self.0.write(offset, source);
    }
}

/// Memoria ed eventi, uguali per ogni lato e direzione.
struct Shares {
    memory: Shared,
    /// Segnalato dall'altra parte.
    wake: Event,
    /// Da segnalare all'altra parte.
    other: Event,
    changed: bool,
}

impl Shares {
    fn notify(&mut self) -> Result<(), CallError> {
        if core::mem::take(&mut self.changed) {
            self.other.signal()?;
        }
        Ok(())
    }
}

/// Handle da inviare al client con [`reply::OPENED`].
pub type Handles = [Option<Handle>; MAX_HANDLES];

fn create() -> Result<(Shares, Handles), CallError> {
    let memory = SharedMemory::new(PORT_LENGTH)?;
    let mapping = memory.map(true)?;
    let [wake, other] = [Event::new()?, Event::new()?];
    // Ciascuna parte può solo svegliare l'altra, non consumarne i segnali.
    let give = |handle: &Handle, right| handle.duplicate(right | Rights::TRANSFER).map(Some);
    let handles = [
        give(&memory.0, Rights::READ | Rights::WRITE)?,
        give(&wake.0, Rights::SIGNAL)?,
        give(&other.0, Rights::WAIT)?,
        None,
    ];
    let shares = Shares {
        memory: Shared(mapping),
        wake,
        other,
        changed: false,
    };
    Ok((shares, handles))
}

/// Lato che aggiunge periodi: il client che riproduce, il driver che registra.
pub struct Sender {
    shares: Shares,
    ring: Producer,
}

impl Sender {
    /// Crea la porta dal lato del driver.
    pub fn create() -> Result<(Self, Handles), CallError> {
        create().map(|(shares, handles)| (Self::new(shares), handles))
    }

    fn new(shares: Shares) -> Self {
        Self {
            shares,
            ring: Producer::default(),
        }
    }

    /// Evento da attendere: l'altra parte ha concluso dei periodi. Più segnali possono unirsi in uno.
    #[must_use]
    pub fn event(&self) -> &Handle {
        &self.shares.wake.0
    }

    /// Periodi inviati e non ancora conclusi. Chi riproduce sa così quanto suono deve ancora uscire.
    pub fn waiting(&self) -> Result<u32, Broken> {
        self.ring.waiting(&self.shares.memory)
    }

    /// Invia un periodo; l'altra parte lo saprà con [`Self::notify`]. Restituisce `false` se non c'è
    /// posto.
    pub fn send(&mut self, period: &Period) -> Result<bool, Broken> {
        self.send_bytes(&encode(period))
    }

    /// Come [`Self::send`], per un periodo già nella forma di [`encode`].
    pub fn send_bytes(&mut self, data: &[u8; PERIOD_LENGTH]) -> Result<bool, Broken> {
        let sent = self.ring.push(&self.shares.memory, data)?;
        self.shares.changed |= sent;
        Ok(sent)
    }

    /// Avvisa l'altra parte, se da allora sono stati inviati periodi.
    pub fn notify(&mut self) -> Result<(), CallError> {
        self.shares.notify()
    }
}

/// Lato che legge periodi: il driver che riproduce, il client che registra.
pub struct Receiver {
    shares: Shares,
    ring: Consumer,
}

impl Receiver {
    /// Crea la porta dal lato del driver.
    pub fn create() -> Result<(Self, Handles), CallError> {
        create().map(|(shares, handles)| (Self::new(shares), handles))
    }

    fn new(shares: Shares) -> Self {
        Self {
            shares,
            ring: Consumer::default(),
        }
    }

    /// Evento da attendere: ci sono periodi. Più segnali possono unirsi in uno.
    #[must_use]
    pub fn event(&self) -> &Handle {
        &self.shares.wake.0
    }

    /// Riceve e conclude un periodo, se c'è.
    pub fn receive(&mut self) -> Result<Option<Period>, Broken> {
        let mut data = [0; PERIOD_LENGTH];
        let taken = self.take_bytes(&mut data)?;
        if taken {
            self.finish();
        }
        Ok(taken.then(|| decode(&data)))
    }

    /// Copia un periodo, se c'è, senza concluderlo.
    pub fn take_bytes(&mut self, target: &mut [u8; PERIOD_LENGTH]) -> Result<bool, Broken> {
        self.ring.take(&self.shares.memory, target)
    }

    /// Conclude il periodo letto da più tempo; l'altra parte lo saprà con [`Self::notify`].
    ///
    /// # Panics
    ///
    /// Vedere [`Consumer::finish`].
    pub fn finish(&mut self) {
        self.ring.finish(&self.shares.memory);
        self.shares.changed = true;
    }

    /// Avvisa l'altra parte, se da allora sono stati conclusi periodi.
    pub fn notify(&mut self) -> Result<(), CallError> {
        self.shares.notify()
    }
}

/// Il driver ha rifiutato la richiesta, usa un altro protocollo oppure non c'è più.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardError {
    /// La porta è di un altro client.
    Busy,
    Refused,
}

/// Scheda audio raggiunta tramite il suo driver.
pub struct Card {
    channel: Channel,
}

impl Card {
    /// Usa la scheda raggiunta dal canale.
    #[must_use]
    pub fn new(channel: Channel) -> Self {
        Self { channel }
    }

    /// Canale su cui il driver avvisa quando termina, chiudendolo.
    #[must_use]
    pub fn channel(&self) -> &Channel {
        &self.channel
    }

    pub fn describe(&self) -> Result<Description, CardError> {
        let mut answer = [0; Description::LENGTH];
        let received = self.ask(DESCRIBE, &[], &mut answer)?;
        Description::decode(&answer[..received.length])
            .filter(|_| received.kind == reply::DESCRIPTION)
            .ok_or(CardError::Refused)
    }

    /// Apre la porta per riprodurre. Quella precedente non funziona più.
    ///
    /// La scheda suona i periodi appena arrivano. Quando la porta o il canale si chiudono, ciò che non
    /// è ancora uscito va perso.
    pub fn play(&self) -> Result<Sender, CardError> {
        self.open(Direction::Playback).map(Sender::new)
    }

    /// Apre la porta per registrare. Quella precedente non funziona più.
    ///
    /// La registrazione comincia subito. Se il client non legge in tempo, i periodi vanno persi.
    pub fn record(&self) -> Result<Receiver, CardError> {
        self.open(Direction::Capture).map(Receiver::new)
    }

    fn open(&self, direction: Direction) -> Result<Shares, CardError> {
        let received = self.ask(OPEN, &direction.encode(), &mut [])?;
        match (received.kind, received.handles) {
            (reply::OPENED, [Some(memory), Some(other), Some(wake), None]) => {
                let memory = SharedMemory(memory)
                    .map(true)
                    .ok()
                    .filter(|memory| memory.length() == PORT_LENGTH)
                    .ok_or(CardError::Refused)?;
                Ok(Shares {
                    memory: Shared(memory),
                    wake: Event(wake),
                    other: Event(other),
                    changed: false,
                })
            }
            (reply::BUSY, _) => Err(CardError::Busy),
            _ => Err(CardError::Refused),
        }
    }

    fn ask(&self, kind: u32, data: &[u8], answer: &mut [u8]) -> Result<Received, CardError> {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        self.channel
            .send(&mut message, TIMEOUT)
            .and_then(|()| self.channel.receive(answer, TIMEOUT))
            .ok()
            .filter(|received| received.protocol == PROTOCOL)
            .ok_or(CardError::Refused)
    }
}

//! Porta di una scheda audio: dal lato del driver, che la crea, e da quello del client.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_rt::ipc::{Channel, Event, Handle, Message, Received};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CallError, MAX_HANDLES, Rights};
use nova_sound::{
    Broken, CLOSE, Consumer, DESCRIBE, Description, Direction, IDENTIFY, Memory, Name, OPEN,
    PERIOD_LENGTH, PORT_LENGTH, PROTOCOL, Period, Producer, decode, encode, reply,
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
    /// Segnalato dall'altra parte. Assente se lo attende qualcun altro.
    wake: Option<Event>,
    /// Da segnalare all'altra parte.
    other: Event,
    changed: bool,
}

impl Shares {
    /// Usa gli handle ricevuti da chi ha creato la porta: memoria, evento da segnalare ed evento da
    /// attendere, che può restare a chi chiama.
    fn accept([memory, other]: [Handle; 2], wake: Option<Handle>) -> Option<Self> {
        let memory = SharedMemory(memory).map(true).ok()?;
        (memory.length() == PORT_LENGTH).then_some(Self {
            memory: Shared(memory),
            wake: wake.map(Event),
            other: Event(other),
            changed: false,
        })
    }

    fn event(&self) -> &Handle {
        match &self.wake {
            Some(event) => &event.0,
            None => panic!("la porta non ha un proprio evento"),
        }
    }

    fn notify(&mut self) -> Result<(), CallError> {
        if core::mem::take(&mut self.changed) {
            self.other.signal()?;
        }
        Ok(())
    }
}

/// Handle da inviare al client con [`reply::OPENED`].
pub type Handles = [Option<Handle>; MAX_HANDLES];

/// Con `common` la porta non ha un proprio evento da attendere.
fn create(common: Option<&Event>) -> Result<(Shares, Handles), CallError> {
    let memory = SharedMemory::new(PORT_LENGTH)?;
    let mapping = memory.map(true)?;
    let other = Event::new()?;
    let wake = match common {
        Some(_) => None,
        None => Some(Event::new()?),
    };
    // Ciascuna parte può solo svegliare l'altra, non consumarne i segnali.
    let give = |handle: &Handle, right| handle.duplicate(right | Rights::TRANSFER).map(Some);
    let handles = [
        give(&memory.0, Rights::READ | Rights::WRITE)?,
        match wake.as_ref().or(common) {
            Some(wake) => give(&wake.0, Rights::SIGNAL)?,
            None => None,
        },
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
        create(None).map(|(shares, handles)| (Self::new(shares), handles))
    }

    /// Come [`Self::create`], ma l'altra parte segnala `event`, comune a più porte.
    pub fn create_with(event: &Event) -> Result<(Self, Handles), CallError> {
        create(Some(event)).map(|(shares, handles)| (Self::new(shares), handles))
    }

    /// Lato del client, dai primi tre handle di [`Self::create`] dell'altro lato. `None` se la memoria
    /// non è quella di una porta.
    #[must_use]
    pub fn accept([memory, other, wake]: [Handle; 3]) -> Option<Self> {
        Shares::accept([memory, other], Some(wake)).map(Self::new)
    }

    /// Come sopra, dai primi due handle: il terzo, l'evento da attendere, resta a chi chiama.
    #[must_use]
    pub fn accept_without_event(handles: [Handle; 2]) -> Option<Self> {
        Shares::accept(handles, None).map(Self::new)
    }

    fn new(shares: Shares) -> Self {
        Self {
            shares,
            ring: Producer::default(),
        }
    }

    /// Evento da attendere: l'altra parte ha concluso dei periodi. Più segnali possono unirsi in uno.
    ///
    /// # Panics
    ///
    /// Se la porta usa un evento comune, o se è rimasto a chi l'ha aperta.
    #[must_use]
    pub fn event(&self) -> &Handle {
        self.shares.event()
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
        create(None).map(|(shares, handles)| (Self::new(shares), handles))
    }

    /// Come [`Self::create`], ma l'altra parte segnala `event`, comune a più porte.
    pub fn create_with(event: &Event) -> Result<(Self, Handles), CallError> {
        create(Some(event)).map(|(shares, handles)| (Self::new(shares), handles))
    }

    /// Lato del client, dai primi tre handle di [`Self::create`] dell'altro lato. `None` se la memoria
    /// non è quella di una porta.
    #[must_use]
    pub fn accept([memory, other, wake]: [Handle; 3]) -> Option<Self> {
        Shares::accept([memory, other], Some(wake)).map(Self::new)
    }

    /// Come sopra, dai primi due handle: il terzo, l'evento da attendere, resta a chi chiama.
    #[must_use]
    pub fn accept_without_event(handles: [Handle; 2]) -> Option<Self> {
        Shares::accept(handles, None).map(Self::new)
    }

    fn new(shares: Shares) -> Self {
        Self {
            shares,
            ring: Consumer::default(),
        }
    }

    /// Evento da attendere: ci sono periodi. Più segnali possono unirsi in uno.
    ///
    /// # Panics
    ///
    /// Se la porta usa un evento comune, o se è rimasto a chi l'ha aperta.
    #[must_use]
    pub fn event(&self) -> &Handle {
        self.shares.event()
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

    /// Periodi che si possono ricevere.
    pub fn waiting(&self) -> Result<u32, Broken> {
        self.ring.waiting(&self.shares.memory)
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

    /// Nome scelto dal produttore. Vuoto se la scheda non ne ha uno.
    pub fn name(&self) -> Result<Name, CardError> {
        let mut answer = [0; Name::MAX];
        let received = self.ask(IDENTIFY, &[], &mut answer)?;
        Ok(if received.kind == reply::NAME {
            Name::decode(&answer[..received.length])
        } else {
            Name::EMPTY
        })
    }

    /// Apre la porta per riprodurre. Quella precedente non funziona più.
    ///
    /// La scheda suona i periodi appena arrivano. Quando la porta o il canale si chiudono, ciò che non
    /// è ancora uscito va perso.
    pub fn play(&self) -> Result<Sender, CardError> {
        Sender::accept(self.open(Direction::Playback)?).ok_or(CardError::Refused)
    }

    /// Apre la porta per registrare. Quella precedente non funziona più.
    ///
    /// La registrazione comincia subito. Se il client non legge in tempo, i periodi vanno persi.
    pub fn record(&self) -> Result<Receiver, CardError> {
        Receiver::accept(self.open(Direction::Capture)?).ok_or(CardError::Refused)
    }

    /// Chiude la porta di questa scheda, se è aperta: la scheda smette subito di suonare o di registrare.
    pub fn close(&self, direction: Direction) -> Result<(), CardError> {
        let received = self.ask(CLOSE, &direction.encode(), &mut [])?;
        if received.kind == reply::CLOSED {
            Ok(())
        } else {
            Err(CardError::Refused)
        }
    }

    fn open(&self, direction: Direction) -> Result<[Handle; 3], CardError> {
        let received = self.ask(OPEN, &direction.encode(), &mut [])?;
        match (received.kind, received.handles) {
            (reply::OPENED, [Some(memory), Some(other), Some(wake), None]) => {
                Ok([memory, other, wake])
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

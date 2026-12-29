//! Porta di una scheda di rete: dal lato del driver, che la crea, e da quello del client.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_ethernet::{
    Broken, Consumer, DESCRIBE, Description, Link, Memory, OPEN, PORT_LENGTH, PROTOCOL, Producer,
    Ring, reply,
};
use nova_rt::ipc::{Channel, Event, Handle, Message, Received};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CallError, MAX_HANDLES, Rights};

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

pub struct Port {
    memory: Shared,
    outgoing: Producer,
    incoming: Consumer,
    /// Segnalato dall'altra parte.
    wake: Event,
    /// Da segnalare all'altra parte.
    other: Event,
    changed: bool,
}

impl Port {
    /// Crea una porta. Restituisce il lato del driver e gli handle da inviare al client con
    /// [`reply::OPENED`].
    pub fn create() -> Result<(Self, [Option<Handle>; MAX_HANDLES]), CallError> {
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
        let port = Self::new(mapping, [Ring::Incoming, Ring::Outgoing], wake, other);
        Ok((port, handles))
    }

    /// Lato del client, dagli handle restituiti da [`Self::create`]. `None` se non sono quelli.
    #[must_use]
    pub fn join(handles: [Option<Handle>; MAX_HANDLES]) -> Option<Self> {
        let [Some(memory), Some(other), Some(wake), None] = handles else {
            return None;
        };
        let memory = SharedMemory(memory).map(true).ok();
        let memory = memory.filter(|memory| memory.length() == PORT_LENGTH)?;
        let rings = [Ring::Outgoing, Ring::Incoming];
        Some(Self::new(memory, rings, Event(wake), Event(other)))
    }

    fn new(memory: Mapping, [outgoing, incoming]: [Ring; 2], wake: Event, other: Event) -> Self {
        Self {
            memory: Shared(memory),
            outgoing: Producer::new(outgoing),
            incoming: Consumer::new(incoming),
            wake,
            other,
            changed: false,
        }
    }

    /// Evento da attendere: ci sono pacchetti da ricevere, di nuovo posto per inviarne o una modifica del cavo. Dopo
    /// l'attesa si riceve e si invia finché è possibile, perché più segnali possono unirsi in uno.
    #[must_use]
    pub fn event(&self) -> &Handle {
        &self.wake.0
    }

    /// Stato del cavo. A ogni modifica il driver segnala [`Self::event`].
    #[must_use]
    pub fn link(&self) -> Link {
        Link::read(&self.memory)
    }

    /// Dal lato del driver, comunica lo stato del cavo; il client lo saprà con [`Self::notify`].
    pub fn set_link(&mut self, link: Link) {
        link.write(&self.memory);
        self.changed = true;
    }

    pub fn has_room(&self) -> Result<bool, Broken> {
        self.outgoing.has_room(&self.memory)
    }

    /// Invia un pacchetto; l'altra parte lo saprà con [`Self::notify`]. Restituisce `false` se non c'è
    /// posto.
    ///
    /// # Panics
    ///
    /// Vedere [`Producer::push`].
    pub fn send(&mut self, packet: &[u8]) -> Result<bool, Broken> {
        let sent = self.outgoing.push(&self.memory, packet)?;
        self.changed |= sent;
        Ok(sent)
    }

    /// Riceve un pacchetto, se c'è, e ne restituisce la lunghezza.
    pub fn receive<const LENGTH: usize>(
        &mut self,
        target: &mut [u8; LENGTH],
    ) -> Result<Option<usize>, Broken> {
        let received = self.incoming.pop(&self.memory, target)?;
        self.changed |= received.is_some();
        Ok(received)
    }

    /// Avvisa l'altra parte, se da allora sono stati inviati o ricevuti pacchetti.
    pub fn notify(&mut self) -> Result<(), CallError> {
        if core::mem::take(&mut self.changed) {
            self.other.signal()?;
        }
        Ok(())
    }
}

/// Il driver ha rifiutato la richiesta, usa un altro protocollo oppure non c'è più.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterfaceError {
    /// La porta è di un altro client.
    Busy,
    Refused,
}

/// Scheda di rete raggiunta tramite il suo driver.
pub struct Interface {
    channel: Channel,
}

impl Interface {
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

    /// Lascia il canale a chi ha già aperto la porta.
    #[must_use]
    pub fn into_channel(self) -> Channel {
        self.channel
    }

    pub fn describe(&self) -> Result<Description, InterfaceError> {
        let mut answer = [0; Description::LENGTH];
        let received = self.ask(DESCRIBE, &mut answer)?;
        Description::decode(&answer[..received.length])
            .filter(|_| received.kind == reply::DESCRIPTION)
            .ok_or(InterfaceError::Refused)
    }

    /// Apre la porta. Quella precedente non funziona più.
    pub fn open(&self) -> Result<Port, InterfaceError> {
        let received = self.ask(OPEN, &mut [])?;
        match received.kind {
            reply::OPENED => Port::join(received.handles).ok_or(InterfaceError::Refused),
            reply::BUSY => Err(InterfaceError::Busy),
            _ => Err(InterfaceError::Refused),
        }
    }

    fn ask(&self, kind: u32, answer: &mut [u8]) -> Result<Received, InterfaceError> {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            ..Message::default()
        };
        self.channel
            .send(&mut message, TIMEOUT)
            .and_then(|()| self.channel.receive(answer, TIMEOUT))
            .ok()
            .filter(|received| received.protocol == PROTOCOL)
            .ok_or(InterfaceError::Refused)
    }
}

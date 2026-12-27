//! Connessione di un programma: trasferisce i dati tra la memoria condivisa e i protocolli.

use core::time::Duration;

use nova_net_client::Shared;
use nova_net_protocol::stream::{self, Broken, Direction, LENGTH, Receiver, Sender, State, Wish};
use nova_net_stack::{Connection as Inner, Refusal, Stack, State as TcpState};
use nova_permissions_client::firewall::Direction as Way;
use nova_rt::ipc::{Channel, Event, Message};
use nova_rt::memory::SharedMemory;
use nova_rt::{CallError, Rights};
use nova_service::Resources;

use crate::network::Owner;

/// Byte trasferiti in un colpo solo.
pub(crate) const CHUNK: usize = 4096;
/// Tempo per inviare i dati rimasti dopo che il programma ha lasciato la connessione.
const CLOSING: Duration = Duration::from_secs(60);

/// Lato del servizio di ciò che condivide con il programma.
pub(crate) struct Side {
    pub(crate) memory: Shared,
    /// Un messaggio sveglia il programma. Quando il servizio termina il canale si chiude, e il programma
    /// lo viene a sapere.
    wake: Channel,
}

impl Side {
    pub(crate) fn signal(&self) {
        // Se la coda è piena il programma ha già di che svegliarsi. Se ha chiuso il canale senza dirlo
        // non attende più nulla.
        let _ = self
            .wake
            .send(&mut Message::default(), Some(Duration::ZERO));
    }
}

pub(crate) struct Connection {
    pub(crate) owner: Owner,
    pub(crate) inner: Inner,
    /// Chi l'ha iniziata.
    pub(crate) way: Way,
    side: Side,
    outgoing: Receiver,
    incoming: Sender,
    state: State,
    /// Ultimi valori scritti dal programma.
    is_prompt: bool,
    calls: u32,
    /// La fine dell'invio è già stata comunicata all'altra parte.
    finished: bool,
    abandoned: bool,
    /// Quando interromperla, se il programma l'ha lasciata.
    end: Option<Duration>,
}

impl Connection {
    /// Crea ciò che si condivide con il programma. `service` è l'evento che sveglia il servizio.
    pub(crate) fn share(service: &Event) -> Result<(Side, Resources), CallError> {
        let memory = SharedMemory::new(LENGTH)?;
        let mapping = memory.map(true)?;
        let [wake, far] = Channel::pair()?;
        let access = Rights::READ | Rights::WRITE | Rights::TRANSFER;
        let signal = Rights::SIGNAL | Rights::TRANSFER;
        let handles = [
            Some(memory.0.duplicate(access)?),
            Some(service.0.duplicate(signal)?),
            Some(far.0),
            None,
        ];
        let memory = Shared(mapping);
        Ok((Side { memory, wake }, handles))
    }

    pub(crate) fn new(owner: Owner, inner: Inner, way: Way, side: Side) -> Self {
        Self {
            owner,
            inner,
            way,
            side,
            outgoing: Receiver::new(Direction::Outgoing),
            incoming: Sender::new(Direction::Incoming),
            state: State::Connecting,
            is_prompt: false,
            calls: 0,
            finished: false,
            abandoned: false,
            end: None,
        }
    }

    /// Il programma non c'è più.
    pub(crate) fn abandon(&mut self) {
        self.abandoned = true;
    }

    pub(crate) fn time_left(&self, now: Duration) -> Option<Duration> {
        self.end.map(|end| end.saturating_sub(now))
    }

    /// Restituisce la connessione ai protocolli, che la concludono se possibile.
    pub(crate) fn end(self, stack: &mut Stack) {
        if self.finished {
            stack.close(self.inner);
        } else {
            stack.abort(self.inner);
        }
    }

    /// Trasferisce ciò che è pronto. Falso se la connessione non serve più.
    pub(crate) fn work(
        &mut self,
        now: Duration,
        stack: &mut Stack,
        buffer: &mut [u8; CHUNK],
    ) -> bool {
        // Un programma che scrive valori impossibili perde solo la propria connessione.
        self.transfer(now, stack, buffer).unwrap_or(false)
    }

    fn transfer(
        &mut self,
        now: Duration,
        stack: &mut Stack,
        buffer: &mut [u8; CHUNK],
    ) -> Result<bool, Broken> {
        let memory = &self.side.memory;
        // Va letto prima dei dati: ciò che il programma ha scritto prima di concludere è già visibile.
        let wish = if self.abandoned {
            Wish::Close
        } else {
            stream::wish(memory)?
        };
        if wish == Wish::Close && now >= *self.end.get_or_insert(now + CLOSING) {
            return Ok(false);
        }
        let is_prompt = stream::is_prompt(memory)?;
        if is_prompt != self.is_prompt {
            self.is_prompt = is_prompt;
            stack.set_prompt(&self.inner, is_prompt);
        }
        let mut can_send = true;
        while !self.finished {
            let count = self.outgoing.peek(memory, buffer)?;
            if count == 0 {
                if wish >= Wish::Finish && stack.state(&self.inner) != TcpState::SynSent {
                    stack.finish(&self.inner);
                    self.finished = true;
                }
                break;
            }
            match stack.send(&self.inner, &buffer[..count]) {
                Ok(0) => break,
                Ok(count) => {
                    self.outgoing.advance(memory, count);
                }
                Err(_) => {
                    can_send = false;
                    break;
                }
            }
        }
        if wish == Wish::Close {
            let connecting = stack.state(&self.inner) == TcpState::SynSent;
            return Ok(can_send && !self.finished && !connecting);
        }

        let state = loop {
            let room = self.incoming.room(memory)?.min(CHUNK);
            if matches!(self.state, State::Ended | State::Finished) {
                break ended_state(stack.state(&self.inner));
            }
            if room == 0 {
                break self.state;
            }
            match stack.receive(&self.inner, &mut buffer[..room]) {
                Ok(0) => break open_state(stack.state(&self.inner)),
                Ok(count) => {
                    self.incoming.push(memory, &buffer[..count])?;
                }
                Err(Refusal::Ended) => break ended_state(stack.state(&self.inner)),
                Err(_) => break State::Closed,
            }
        };
        let mut signal = self.outgoing.take_signal() | self.incoming.take_signal();
        if state != self.state {
            self.state = state;
            stream::set_state(memory, state);
            signal = true;
        }
        let calls = stream::calls(memory);
        if calls != self.calls {
            self.calls = calls;
            signal = true;
        }
        if signal {
            self.side.signal();
        }
        Ok(true)
    }
}

/// Stato finché l'altra parte non ha concluso.
fn open_state(state: TcpState) -> State {
    match state {
        TcpState::SynSent | TcpState::SynReceived => State::Connecting,
        _ => State::Open,
    }
}

/// Stato dopo che l'altra parte ha concluso: si può ancora inviare finché la connessione esiste.
fn ended_state(state: TcpState) -> State {
    match state {
        TcpState::Closed | TcpState::TimeWait => State::Finished,
        _ => State::Ended,
    }
}

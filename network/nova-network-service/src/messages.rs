//! Porta UDP di un programma: trasferisce i messaggi tra la memoria condivisa e i protocolli.

use alloc::vec::Vec;
use core::net::SocketAddrV4;
use core::time::Duration;

use nova_net_protocol::message::{MAX_MESSAGE, MessageReceiver, MessageSender};
use nova_net_protocol::stream::{self, Broken, Direction, State, Wish};
use nova_net_stack::{Port, Stack};

use crate::connection::Side;

/// Tempo per inviare i messaggi rimasti dopo che il programma ha lasciato la porta.
const CLOSING: Duration = Duration::from_secs(5);
/// Computer contattati per ultimi, di cui si accettano le risposte.
const MAX_CONTACTS: usize = 64;

pub(crate) struct Messages {
    /// Numero del client.
    pub(crate) client: u64,
    port: Port,
    side: Side,
    outgoing: MessageReceiver,
    incoming: MessageSender,
    /// Con `None` si accettano messaggi da tutti.
    contacts: Option<Vec<SocketAddrV4>>,
    state: State,
    /// Restano messaggi del programma per cui i protocolli non avevano posto.
    is_waiting: bool,
    abandoned: bool,
    /// Quando chiudere la porta, se il programma l'ha lasciata.
    end: Option<Duration>,
}

impl Messages {
    /// `is_open` indica se accettare messaggi anche da chi il programma non ha contattato.
    pub(crate) fn new(client: u64, port: Port, side: Side, is_open: bool, stack: &Stack) -> Self {
        // Il programma può inviare appena riceve la porta.
        let state = current_state(stack);
        stream::set_state(&side.memory, state);
        Self {
            client,
            port,
            side,
            outgoing: MessageReceiver::new(Direction::Outgoing),
            incoming: MessageSender::new(Direction::Incoming),
            contacts: (!is_open).then(Vec::new),
            state,
            is_waiting: false,
            abandoned: false,
            end: None,
        }
    }

    /// Il programma non c'è più.
    pub(crate) fn abandon(&mut self) {
        self.abandoned = true;
    }

    pub(crate) fn time_left(&self, now: Duration, stack: &mut Stack) -> Option<Duration> {
        // Finché i protocolli hanno messaggi da inviare indicano loro quando riprovare.
        if self.is_waiting && !stack.has_unsent(&self.port) {
            return Some(Duration::ZERO);
        }
        self.end.map(|end| end.saturating_sub(now))
    }

    pub(crate) fn end(self, stack: &mut Stack) {
        stack.unbind(self.port);
    }

    /// Trasferisce ciò che è pronto. Falso se la porta non serve più.
    pub(crate) fn work(&mut self, now: Duration, stack: &mut Stack) -> bool {
        // Un programma che scrive valori impossibili perde solo la propria porta.
        self.transfer(now, stack).unwrap_or(false)
    }

    fn transfer(&mut self, now: Duration, stack: &mut Stack) -> Result<bool, Broken> {
        let memory = &self.side.memory;
        // Va letto prima dei messaggi: quelli scritti prima di chiudere sono già visibili.
        let is_closing = self.abandoned || stream::wish(memory)? == Wish::Close;
        if is_closing && now >= *self.end.get_or_insert(now + CLOSING) {
            return Ok(false);
        }
        let mut buffer = [0; MAX_MESSAGE];
        self.is_waiting = false;
        while let Some((length, remote)) = self.outgoing.peek(memory, &mut buffer)? {
            // Un messaggio che non può partire si perde, come succede anche lungo la strada.
            if stack.send_to(&self.port, &buffer[..length], remote) == Ok(false) {
                self.is_waiting = true;
                break;
            }
            self.outgoing.advance(memory, length);
            if let Some(contacts) = &mut self.contacts {
                contacts.retain(|contact| *contact != remote);
                if contacts.len() == MAX_CONTACTS {
                    contacts.remove(0);
                }
                contacts.push(remote);
            }
        }
        if is_closing {
            return Ok(self.is_waiting || stack.has_unsent(&self.port));
        }

        while self.incoming.has_room(memory)?
            && let Some((length, remote)) = stack.receive_from(&self.port, &mut buffer)
        {
            let contacts = self.contacts.as_ref();
            if contacts.is_none_or(|contacts| contacts.contains(&remote)) {
                self.incoming.push(memory, &buffer[..length], remote)?;
            }
        }
        let mut signal = self.outgoing.take_signal() | self.incoming.take_signal();
        let state = current_state(stack);
        if state != self.state {
            self.state = state;
            stream::set_state(memory, state);
            signal = true;
        }
        if signal {
            self.side.signal();
        }
        Ok(true)
    }
}

/// Aperta quando il computer ha un indirizzo.
fn current_state(stack: &Stack) -> State {
    match stack.configuration() {
        Some(_) => State::Open,
        None => State::Connecting,
    }
}

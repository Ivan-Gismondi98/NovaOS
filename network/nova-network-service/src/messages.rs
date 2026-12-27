//! Porta UDP di un programma: trasferisce i messaggi tra la memoria condivisa e i protocolli.

use alloc::vec::Vec;
use core::net::SocketAddr;
use core::time::Duration;

use nova_net_protocol::message::{MAX_MESSAGE, MessageReceiver, MessageSender, Reach};
use nova_net_protocol::stream::{self, Broken, Direction, Wish};
use nova_net_stack::{Port, Stack};
use nova_permissions_client::firewall::{Direction as Way, Transport};

use crate::connection::Side;
use crate::guard::Guard;
use crate::network::{Client, Filter, Owner};

/// Tempo per inviare i messaggi rimasti dopo che il programma ha lasciato la porta.
const CLOSING: Duration = Duration::from_secs(5);
/// Computer ricordati, gli ultimi con cui la porta ha comunicato.
const MAX_CONTACTS: usize = 64;

pub(crate) struct Messages {
    pub(crate) owner: Owner,
    port: Port,
    side: Side,
    outgoing: MessageReceiver,
    incoming: MessageSender,
    /// Accetta messaggi anche da chi il programma non ha contattato.
    is_open: bool,
    /// Può scrivere per primo ai dispositivi della rete locale.
    has_local: bool,
    /// Chi il programma ha contattato, che può sempre rispondere, e chi gli ha scritto dalla rete locale, a cui il
    /// programma può sempre rispondere.
    contacts: Contacts,
    reach: Reach,
    /// Restano messaggi del programma per cui i protocolli non avevano posto.
    is_waiting: bool,
    abandoned: bool,
    /// Quando chiudere la porta, se il programma l'ha lasciata.
    end: Option<Duration>,
}

impl Messages {
    /// `is_open` indica se accettare messaggi anche da chi il programma non ha contattato.
    pub(crate) fn new(
        client: &Client,
        port: Port,
        side: Side,
        is_open: bool,
        stack: &Stack,
    ) -> Self {
        // Il programma può inviare appena riceve la porta.
        let reach = current_reach(stack);
        reach.write(&side.memory);
        Self {
            owner: client.owner.clone(),
            port,
            side,
            outgoing: MessageReceiver::new(Direction::Outgoing),
            incoming: MessageSender::new(Direction::Incoming),
            is_open,
            has_local: client.access.has_local,
            contacts: Contacts::default(),
            reach,
            is_waiting: false,
            abandoned: false,
            end: None,
        }
    }

    /// Il programma non c'è più.
    pub(crate) fn abandon(&mut self) {
        self.abandoned = true;
    }

    /// Le regole del firewall sono cambiate: chi ha già comunicato non ha più la precedenza.
    pub(crate) fn forget(&mut self) {
        self.contacts = Contacts::default();
    }

    pub(crate) fn time_left(&self, now: Duration, stack: &mut Stack) -> Option<Duration> {
        // Finché i protocolli hanno messaggi da inviare indicano loro quando riprovare.
        if self.is_waiting && !stack.has_unsent(&self.port) {
            return Some(Duration::ZERO);
        }
        self.end.map(|end| end.saturating_sub(now))
    }

    /// Vero se il programma l'ha lasciata.
    pub(crate) fn is_closing(&self) -> bool {
        self.end.is_some()
    }

    pub(crate) fn end(self, stack: &mut Stack) {
        stack.unbind(self.port);
    }

    /// Trasferisce ciò che è pronto. Falso se la porta non serve più.
    pub(crate) fn work(&mut self, now: Duration, stack: &mut Stack, guard: &Guard) -> bool {
        // Un programma che scrive valori impossibili perde solo la propria porta.
        self.transfer(now, stack, guard).unwrap_or(false)
    }

    fn transfer(
        &mut self,
        now: Duration,
        stack: &mut Stack,
        guard: &Guard,
    ) -> Result<bool, Broken> {
        let filter = Filter::new(guard, &self.owner, Transport::Udp, stack.number(&self.port));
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
            let is_reachable = self.has_local
                || !stack.is_local(remote.ip())
                || self.is_open && self.contacts.contains(remote);
            let is_allowed = is_reachable && !filter.blocks(stack, Way::Outgoing, remote);
            if is_allowed && stack.send_to(&self.port, &buffer[..length], remote) == Ok(false) {
                self.is_waiting = true;
                break;
            }
            self.outgoing.advance(memory, length);
            if is_allowed {
                self.contacts.add(remote);
            }
        }
        if is_closing {
            return Ok(self.is_waiting || stack.has_unsent(&self.port));
        }

        while self.incoming.has_room(memory)?
            && let Some((length, remote)) = stack.receive_from(&self.port, &mut buffer)
        {
            if !self.contacts.contains(remote) {
                if !self.is_open || filter.blocks(stack, Way::Incoming, remote) {
                    continue;
                }
                if !self.has_local && stack.is_local(remote.ip()) {
                    self.contacts.add(remote);
                }
            }
            self.incoming.push(memory, &buffer[..length], remote)?;
        }
        let mut signal = self.outgoing.take_signal() | self.incoming.take_signal();
        let reach = current_reach(stack);
        if reach != self.reach {
            self.reach = reach;
            reach.write(memory);
            signal = true;
        }
        if signal {
            self.side.signal();
        }
        Ok(true)
    }
}

/// Gli ultimi indirizzi aggiunti.
#[derive(Default)]
struct Contacts(Vec<SocketAddr>);

impl Contacts {
    fn contains(&self, address: SocketAddr) -> bool {
        self.0.contains(&address)
    }

    fn add(&mut self, address: SocketAddr) {
        self.0.retain(|contact| *contact != address);
        if self.0.len() == MAX_CONTACTS {
            self.0.remove(0);
        }
        self.0.push(address);
    }
}

fn current_reach(stack: &Stack) -> Reach {
    Reach {
        v4: stack.configuration().is_some(),
        v6: stack.addresses_v6().next().is_some(),
    }
}

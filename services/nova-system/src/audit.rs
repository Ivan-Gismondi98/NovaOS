//! Operazioni di questo programma da scrivere nel registro.
//!
//! Il programma iniziale non deve mai attendere il registro: le operazioni aspettano in una coda e si
//! inviano una alla volta. Se il servizio si interrompe si ripete l'ultima, che può quindi comparire
//! due volte.

use alloc::collections::VecDeque;
use alloc::string::String;
use core::time::Duration;

use nova_audit_log::{Event, MAX_EVENT, PROTOCOL, RECORD, RECORDED, Result as Outcome};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Se il registro resta fermo a lungo, si rinuncia alle operazioni più recenti.
const MAX_PENDING: usize = 64;

struct Pending {
    action: &'static str,
    subject: String,
    result: Outcome,
}

/// Collegamento a un servizio che questo programma non attende mai.
pub(crate) enum Link {
    Closed,
    /// Il gestore dei servizi deve rispondere.
    Connecting,
    Idle(Channel),
    /// Il servizio deve rispondere alla prima richiesta della coda.
    Waiting(Channel),
    /// Il servizio non esiste o è stato abbandonato.
    Unavailable,
}

pub(crate) struct Audit {
    link: Link,
    pending: VecDeque<Pending>,
}

impl Audit {
    pub(crate) fn new() -> Self {
        Self {
            link: Link::Closed,
            pending: VecDeque::new(),
        }
    }

    pub(crate) fn record(&mut self, action: &'static str, subject: &str, result: Outcome) {
        if matches!(self.link, Link::Unavailable) || self.pending.len() == MAX_PENDING {
            log!("Operazione non registrata: {action} {subject} {result:?}");
            return;
        }
        self.pending.push_back(Pending {
            action,
            subject: subject.into(),
            result,
        });
    }

    pub(crate) fn is_done(&self) -> bool {
        self.pending.is_empty()
    }

    /// Canale da cui si attende una risposta.
    pub(crate) fn handle(&self) -> Option<&Handle> {
        match &self.link {
            Link::Waiting(channel) => Some(&channel.0),
            _ => None,
        }
    }

    /// Risposta del gestore dei servizi a una richiesta di collegamento.
    pub(crate) fn connected(&mut self, channel: Option<Channel>) {
        if let Some(channel) = channel {
            self.link = Link::Idle(channel);
            return;
        }
        self.link = Link::Unavailable;
        for Pending {
            action,
            subject,
            result,
        } in self.pending.drain(..)
        {
            log!("Operazione non registrata: {action} {subject} {result:?}");
        }
    }

    /// Prosegue finché non serve attendere una risposta. Restituisce vero se serve un canale verso il
    /// registro, da consegnare con [`Self::connected`].
    pub(crate) fn advance(&mut self) -> bool {
        while let Some(first) = self.pending.front() {
            self.link = match core::mem::replace(&mut self.link, Link::Closed) {
                Link::Closed => {
                    self.link = Link::Connecting;
                    return true;
                }
                Link::Idle(channel) => {
                    if first.send(&channel).is_ok() {
                        Link::Waiting(channel)
                    } else {
                        Link::Closed
                    }
                }
                Link::Waiting(channel) => match channel.receive(&mut [0; 8], NOW) {
                    Ok(received) => {
                        if (received.protocol, received.kind) != (PROTOCOL, RECORDED) {
                            let Pending {
                                action, subject, ..
                            } = first;
                            log!("Operazione rifiutata dal registro: {action} {subject}");
                        }
                        self.pending.pop_front();
                        Link::Idle(channel)
                    }
                    Err(CallError::TimedOut) => {
                        self.link = Link::Waiting(channel);
                        return false;
                    }
                    Err(_) => Link::Closed,
                },
                other => {
                    self.link = other;
                    return false;
                }
            };
        }
        false
    }
}

impl Pending {
    fn send(&self, channel: &Channel) -> Result<(), CallError> {
        let event = Event {
            action: self.action,
            subject: &self.subject,
            result: self.result,
        };
        let mut data = [0; MAX_EVENT];
        let mut message = Message {
            protocol: PROTOCOL,
            kind: RECORD,
            // Un nome non valido arriva vuoto e il registro lo rifiuta.
            data: event.encode(&mut data).unwrap_or_default(),
            ..Message::default()
        };
        channel.send(&mut message, NOW)
    }
}

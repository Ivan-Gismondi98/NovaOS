//! Traduzione dei nomi con un server cifrato, affidata a un altro servizio.
//!
//! Finché un amministratore ha scelto un server, nessun nome esce in chiaro: se l'altro servizio non c'è, o il server non
//! dimostra di essere quello scelto, il nome resta senza indirizzi.

use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use nova_net_protocol::names::{Answer, Keys, Order, State, Wanted};
use nova_net_protocol::{Addresses, MAX_LENGTH, MAX_NAME, PROTOCOL};
use nova_permissions_client::firewall::NameServer;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};

/// Attesa di una risposta: anche il primo collegamento al server, e il servizio che deve ancora partire.
const TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) struct Question {
    id: u16,
    name: String,
    wanted: Wanted,
    end: Duration,
}

/// Esito di una domanda. `None` se il nome non ha indirizzi, o se non si è potuto sapere.
#[expect(
    clippy::large_enum_variant,
    reason = "vive solo il tempo di essere consegnato"
)]
pub(crate) enum Found {
    Addresses(Option<Addresses>),
    Keys(Option<Keys>),
}

/// Numero di una domanda, nome e che cosa se ne vuole sapere.
pub(crate) type Pending = (u16, String, Wanted);

#[derive(Default)]
pub(crate) struct Names {
    /// Verso il servizio che traduce. `None` finché non lo chiede.
    channel: Option<Channel>,
    server: Option<NameServer>,
    state: State,
    /// Numero della prossima domanda.
    next: u16,
    /// Domande che il canale non ha ancora accettato.
    waiting: Vec<Pending>,
    answers: Vec<(u16, Found)>,
}

impl Names {
    pub(crate) fn object(&self) -> Option<&Handle> {
        self.channel.as_ref().map(|channel| &channel.0)
    }

    pub(crate) fn is_encrypted(&self) -> bool {
        self.server.is_some()
    }

    pub(crate) fn state(&self) -> State {
        self.state
    }

    /// Un servizio nuovo riceve il server e le domande senza risposta.
    pub(crate) fn join(
        &mut self,
        pending: impl Iterator<Item = Pending>,
    ) -> Result<Channel, CallError> {
        let [near, far] = Channel::pair()?;
        self.channel = Some(near);
        self.waiting = pending.collect();
        self.tell_server();
        self.flush();
        Ok(far)
    }

    /// Restituisce `true` se il server è cambiato.
    pub(crate) fn choose(&mut self, server: Option<&NameServer>) -> bool {
        if self.server.as_ref() == server {
            return false;
        }
        self.server = server.cloned();
        self.waiting.clear();
        self.answers.clear();
        self.tell_server();
        true
    }

    fn tell_server(&mut self) {
        self.state = if self.is_encrypted() {
            State::Waiting
        } else {
            State::Plain
        };
        let server = self.server.as_ref();
        let order = Order::Use(server.map(|server| (server.address, &*server.name)));
        // Una coda piena significa che l'altro servizio è bloccato: ne verrà uno nuovo.
        if self
            .channel
            .as_ref()
            .is_some_and(|channel| send(channel, &order).is_err())
        {
            self.channel = None;
        }
    }

    /// `None` se il nome è troppo lungo.
    pub(crate) fn ask(&mut self, name: &str, wanted: Wanted) -> Option<Question> {
        if name.is_empty() || name.len() > MAX_NAME {
            return None;
        }
        self.next = self.next.wrapping_add(1);
        let id = self.next;
        // Altrimenti la riceverà il prossimo servizio, se qualcuno l'attende ancora.
        if self.channel.is_some() {
            self.waiting.push((id, name.into(), wanted));
            self.flush();
        }
        Some(Question {
            id,
            name: name.into(),
            wanted,
            end: nova_rt::now() + TIMEOUT,
        })
    }

    fn flush(&mut self) {
        let Some(channel) = &self.channel else {
            return;
        };
        while let Some((id, name, wanted)) = self.waiting.first() {
            match send(channel, &Order::Ask(*id, name, *wanted)) {
                Ok(()) => {
                    self.waiting.remove(0);
                }
                Err(CallError::TimedOut) => return,
                Err(_) => {
                    self.channel = None;
                    return;
                }
            }
        }
    }

    /// Legge ciò che l'altro servizio ha risposto.
    pub(crate) fn work(&mut self) {
        let mut data = [0; MAX_LENGTH];
        while let Some(channel) = &self.channel {
            let answer = match channel.receive(&mut data, Some(Duration::ZERO)) {
                Ok(received) if received.protocol == PROTOCOL => {
                    Answer::decode(received.kind, &data[..received.length])
                }
                Err(CallError::TimedOut) => break,
                _ => None,
            };
            match answer {
                Some(Answer::State(state)) if self.is_encrypted() => self.state = state,
                Some(Answer::State(_)) => {}
                Some(Answer::Addresses(id, addresses)) => {
                    self.answers.push((id, Found::Addresses(addresses)));
                }
                Some(Answer::Keys(id, keys)) => self.answers.push((id, Found::Keys(keys))),
                None => {
                    self.channel = None;
                    if self.is_encrypted() {
                        self.state = State::Waiting;
                    }
                }
            }
        }
        self.flush();
    }

    /// Esito di una domanda. `None` se bisogna ancora attendere.
    pub(crate) fn answer(&mut self, question: &Question, now: Duration) -> Option<Found> {
        let place = self.answers.iter().position(|(id, _)| *id == question.id);
        match place {
            Some(place) => Some(self.answers.swap_remove(place).1),
            None if now < question.end => None,
            None => Some(question.failed()),
        }
    }

    /// Le risposte che nessuno attende più si perdono.
    pub(crate) fn forget_answers(&mut self) {
        self.answers.clear();
    }
}

impl Question {
    pub(crate) fn time_left(&self, now: Duration) -> Duration {
        self.end.saturating_sub(now)
    }

    pub(crate) fn repeat(&self) -> Pending {
        (self.id, self.name.clone(), self.wanted)
    }

    /// Ciò che si risponde se nessuno lo sa dire.
    pub(crate) fn failed(&self) -> Found {
        match self.wanted {
            Wanted::Addresses => Found::Addresses(None),
            Wanted::Keys => Found::Keys(None),
        }
    }
}

/// Non attende: il servizio di rete serve anche altri.
fn send(channel: &Channel, order: &Order<'_>) -> Result<(), CallError> {
    let mut data = [0; MAX_LENGTH];
    // I nomi hanno già una lunghezza valida.
    let (kind, length) = order.encode(&mut data).ok_or(CallError::Size)?;
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data: &data[..length],
        ..Message::default()
    };
    channel.send(&mut message, Some(Duration::ZERO))
}

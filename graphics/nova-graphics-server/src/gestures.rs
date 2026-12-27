//! Collegamento al NOVA Gesture Manager, che riconosce i gesti in un processo a parte.

use alloc::vec::Vec;
use core::time::Duration;

use nova_gestures::{MAX_LENGTH, Outcome, PROTOCOL, Request, SERVICE};
use nova_preferences::Gestures as Choices;
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_service::Manager;

/// Attesa prima di cercare di nuovo il servizio, che intanto riparte.
const RETRY: Duration = Duration::from_millis(100);
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Se il servizio non c'è i gesti non hanno effetto, e le dita restano alla finestra.
pub(crate) struct Gestures {
    channel: Option<Channel>,
    /// Quando cercare il servizio. `None` se è collegato o non tornerà più.
    next_attempt: Option<Duration>,
    /// Richieste senza risposta.
    waiting: usize,
    /// Le prime risposte in arrivo riguardano dita che non ci sono più.
    outdated: usize,
}

impl Gestures {
    pub(crate) fn new() -> Self {
        Self {
            channel: None,
            next_attempt: Some(Duration::ZERO),
            waiting: 0,
            outdated: 0,
        }
    }

    pub(crate) fn handle(&self) -> Option<&Handle> {
        self.channel.as_ref().map(|channel| &channel.0)
    }

    pub(crate) fn next_attempt(&self) -> Option<Duration> {
        self.next_attempt
    }

    /// Cerca il servizio, se è il momento.
    pub(crate) fn connect(
        &mut self,
        manager: &mut Manager,
        choices: &Choices,
    ) -> Result<(), CallError> {
        if self
            .next_attempt
            .take_if(|next| *next <= nova_rt::now())
            .is_some()
        {
            self.channel = manager.connect(SERVICE)?;
            self.send(&[Request::Configure(choices.clone())]);
            log!(
                "Gesti {}",
                if self.channel.is_some() {
                    "pronti"
                } else {
                    "non disponibili"
                }
            );
        }
        Ok(())
    }

    fn disconnect(&mut self) {
        *self = Self {
            next_attempt: Some(nova_rt::now() + RETRY),
            ..Self::new()
        };
        log!("Gesti interrotti");
    }

    pub(crate) fn send(&mut self, requests: &[Request]) {
        for request in requests {
            let Some(channel) = &self.channel else {
                return;
            };
            if *request == Request::Reset {
                self.outdated = self.waiting;
            }
            let mut data = [0; MAX_LENGTH];
            let (kind, length) = request.encode(&mut data);
            let mut message = Message {
                protocol: PROTOCOL,
                kind,
                data: &data[..length],
                ..Message::default()
            };
            // Un servizio che non legge non deve far attendere il puntatore.
            if channel.send(&mut message, NOW).is_err() {
                self.disconnect();
                return;
            }
            self.waiting += 1;
        }
    }

    /// Esiti arrivati, in ordine.
    pub(crate) fn read(&mut self) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        while let Some(channel) = &self.channel {
            let mut data = [0; MAX_LENGTH];
            let outcome = match channel.receive(&mut data, NOW) {
                Err(CallError::TimedOut) => break,
                Ok(received) if received.protocol == PROTOCOL && self.waiting > 0 => {
                    Outcome::decode(received.kind, &data[..received.length])
                }
                _ => None,
            };
            let Some(outcome) = outcome else {
                self.disconnect();
                break;
            };
            self.waiting -= 1;
            if self.outdated > 0 {
                self.outdated -= 1;
            } else {
                outcomes.push(outcome);
            }
        }
        outcomes
    }
}

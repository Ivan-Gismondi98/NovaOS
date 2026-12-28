//! Richieste al servizio della VPN, da un thread a parte: la scrivania non deve attendere una rete lenta.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_vpn_client::{Door, Error, Failure, Vpn};

use crate::{VpnChange, Vpns};

const NOW: Option<Duration> = Some(Duration::ZERO);

pub(crate) struct Answer {
    /// Assenti se il servizio non risponde.
    pub(crate) vpns: Option<Vpns>,
    /// Perché la modifica non è riuscita.
    pub(crate) failure: Option<Failure>,
}

pub(crate) struct VpnLink {
    /// Una modifica, o la sola lettura.
    orders: Sender<Option<VpnChange>>,
    answers: Receiver<Answer>,
    /// Si legge quando c'è una risposta.
    wake: Channel,
}

/// Il servizio, che si riapre dopo una sua interruzione.
struct Service {
    door: Door,
    vpn: Option<Vpn>,
}

impl Service {
    fn perform<T>(&mut self, operation: impl Fn(&Vpn) -> Result<T, Error>) -> Result<T, Error> {
        if let Some(vpn) = &self.vpn {
            match operation(vpn) {
                Err(Error::Unavailable) => self.vpn = None,
                result => return result,
            }
        }
        let vpn = self.door.open()?;
        let result = operation(&vpn);
        if !matches!(result, Err(Error::Unavailable)) {
            self.vpn = Some(vpn);
        }
        result
    }

    fn answer(&mut self, change: Option<VpnChange>) -> Answer {
        let result = self.perform(|vpn| match change {
            Some(VpnChange::Connect(id)) => vpn.connect(id),
            Some(VpnChange::Disconnect) => vpn.disconnect(),
            None => Ok(()),
        });
        let vpns = self.perform(|vpn| {
            let mut entries = Vec::new();
            while let Some(entry) = vpn.entry(entries.len() as u32)? {
                entries.push((entry.id, entry.name));
            }
            Ok(Vpns {
                entries,
                state: vpn.state()?,
            })
        });
        Answer {
            vpns: vpns.ok(),
            failure: result.err().map(|error| match error {
                Error::Refused(failure) => failure,
                Error::Invalid(_) | Error::Unavailable => Failure::Unavailable,
            }),
        }
    }
}

impl VpnLink {
    pub(crate) fn start(door: Door) -> Result<Self, CallError> {
        let [wake, far] = Channel::pair()?;
        let (orders, received) = channel();
        let (sender, answers) = channel();
        thread::spawn(move || {
            let mut service = Service { door, vpn: None };
            for change in received {
                if sender.send(service.answer(change)).is_err() {
                    return;
                }
                // Se non entra, la scrivania ha già un avviso da leggere.
                let _ = far.send(&mut Message::default(), NOW);
            }
        });
        Ok(Self {
            orders,
            answers,
            wake,
        })
    }

    pub(crate) fn ask(&self, change: Option<VpnChange>) {
        // Il thread finisce solo con la scrivania.
        let _ = self.orders.send(change);
    }

    pub(crate) fn handle(&self) -> &Handle {
        &self.wake.0
    }

    pub(crate) fn answer(&self) -> Option<Answer> {
        while self.wake.receive(&mut [], NOW).is_ok() {}
        self.answers.try_recv().ok()
    }
}

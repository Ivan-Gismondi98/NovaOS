//! Servizi della scrivania, che restano collegati alla sessione anche quando lei si interrompe.
//!
//! Un canale ha un solo possessore e si chiude con lui: la scrivania riceve quindi un canale nuovo a ogni avvio, e qui
//! si inoltrano le sue richieste e le risposte. Ogni richiesta ha una sola risposta.

use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::{CallError, MAX_DATA};

const NOW: Option<core::time::Duration> = Some(core::time::Duration::ZERO);

pub(crate) struct Relay {
    name: &'static str,
    /// Assente se il servizio ha chiuso il canale.
    service: Option<Channel>,
    /// Assente se la scrivania non è in esecuzione, o ha chiuso il proprio.
    desktop: Option<Channel>,
    /// Il servizio deve ancora rispondere.
    is_pending: bool,
    /// La risposta attesa spetta a una scrivania che non c'è più.
    is_stale: bool,
}

impl Relay {
    pub(crate) fn new(name: &'static str, service: Channel) -> Self {
        Self {
            name,
            service: Some(service),
            desktop: None,
            is_pending: false,
            is_stale: false,
        }
    }

    /// Crea il canale per una nuova scrivania. `None` se il servizio non risponde più.
    pub(crate) fn open(&mut self) -> Result<Option<(&'static str, Channel)>, CallError> {
        self.close();
        if self.service.is_none() {
            return Ok(None);
        }
        let [near, far] = Channel::pair()?;
        self.desktop = Some(near);
        Ok(Some((self.name, far)))
    }

    /// La scrivania non c'è più.
    pub(crate) fn close(&mut self) {
        self.desktop = None;
        self.is_stale = self.is_pending;
    }

    /// Da attendere: prima la risposta, poi un'altra richiesta.
    pub(crate) fn handle(&self) -> Option<&Handle> {
        let channel = if self.is_pending {
            &self.service
        } else {
            &self.desktop
        };
        channel.as_ref().map(|channel| &channel.0)
    }

    /// Inoltra al massimo una risposta e una richiesta.
    pub(crate) fn forward(&mut self) {
        if self.is_pending
            && let Some(service) = &self.service
        {
            match pass(service, self.desktop.as_ref().filter(|_| !self.is_stale)) {
                Passed::Nothing => return,
                Passed::Done => {
                    self.is_pending = false;
                    self.is_stale = false;
                }
                Passed::NoSource => {
                    self.service = None;
                    self.desktop = None;
                    self.is_pending = false;
                }
                Passed::NoTarget => {
                    self.desktop = None;
                    self.is_pending = false;
                }
            }
        }
        let (Some(desktop), Some(service)) = (&self.desktop, &self.service) else {
            return;
        };
        match pass(desktop, Some(service)) {
            Passed::Nothing => {}
            Passed::Done => self.is_pending = true,
            Passed::NoSource => self.desktop = None,
            Passed::NoTarget => {
                self.service = None;
                self.desktop = None;
            }
        }
    }
}

enum Passed {
    Nothing,
    Done,
    NoSource,
    NoTarget,
}

/// Porta un messaggio da un canale all'altro, handle compresi. Senza destinatario lo butta.
fn pass(source: &Channel, target: Option<&Channel>) -> Passed {
    let mut data = [0; MAX_DATA];
    let received = match source.receive(&mut data, NOW) {
        Ok(received) => received,
        Err(CallError::TimedOut) => return Passed::Nothing,
        Err(_) => return Passed::NoSource,
    };
    let Some(target) = target else {
        return Passed::Done;
    };
    let mut message = Message {
        protocol: received.protocol,
        kind: received.kind,
        data: &data[..received.length],
        handles: received.handles,
    };
    match target.send(&mut message, NOW) {
        Ok(()) => Passed::Done,
        // Chi non svuota la propria coda non segue il protocollo.
        Err(_) => Passed::NoTarget,
    }
}

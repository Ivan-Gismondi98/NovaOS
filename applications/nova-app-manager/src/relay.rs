//! Servizi della sessione per la scrivania e per le applicazioni del sistema, che restano collegati anche quando chi li
//! usa si interrompe.
//!
//! Un canale ha un solo possessore e si chiude con lui: ogni programma riceve quindi un canale nuovo a ogni avvio, e
//! qui si inoltrano le sue richieste e le risposte. Ogni richiesta ha una sola risposta, e il servizio ne riceve una
//! alla volta.

use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::{CallError, MAX_DATA};

const NOW: Option<core::time::Duration> = Some(core::time::Duration::ZERO);

struct Client {
    /// Numero del programma.
    id: u32,
    channel: Channel,
}

pub(crate) struct Relay {
    name: &'static str,
    /// Assente se il servizio ha chiuso il canale.
    service: Option<Channel>,
    /// Prima chi non riceve risposta da più tempo.
    clients: Vec<Client>,
    /// Programma a cui spetta la risposta attesa. Può non esserci più.
    pending: Option<u32>,
}

impl Relay {
    pub(crate) fn new(name: &'static str, service: Channel) -> Self {
        Self {
            name,
            service: Some(service),
            clients: Vec::new(),
            pending: None,
        }
    }

    pub(crate) fn name(&self) -> &'static str {
        self.name
    }

    /// Crea il canale per il programma `id`. `None` se il servizio non risponde più.
    pub(crate) fn open(&mut self, id: u32) -> Result<Option<(&'static str, Channel)>, CallError> {
        self.close(id);
        if self.service.is_none() {
            return Ok(None);
        }
        let [near, far] = Channel::pair()?;
        self.clients.push(Client { id, channel: near });
        Ok(Some((self.name, far)))
    }

    /// Il programma non c'è più.
    pub(crate) fn close(&mut self, id: u32) {
        self.clients.retain(|client| client.id != id);
        if self.pending == Some(id) {
            // La risposta non deve andare a chi lo sostituisce con lo stesso numero.
            self.pending = Some(NOBODY);
        }
    }

    /// Da attendere: prima la risposta, poi un'altra richiesta.
    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        let service = self.service.iter().filter(|_| self.pending.is_some());
        let clients = self.clients.iter().filter(|_| self.pending.is_none());
        service
            .chain(clients.map(|client| &client.channel))
            .map(|channel| &channel.0)
    }

    /// Inoltra al massimo una risposta e una richiesta.
    pub(crate) fn forward(&mut self) {
        let Some(service) = &self.service else {
            return;
        };
        if let Some(id) = self.pending {
            let target = self.clients.iter().find(|client| client.id == id);
            match pass(service, target.map(|client| &client.channel)) {
                Passed::Nothing => return,
                Passed::Done => {}
                Passed::NoSource => {
                    self.lose_service();
                    return;
                }
                Passed::NoTarget => self.clients.retain(|client| client.id != id),
            }
            self.pending = None;
        }
        let mut index = 0;
        while let Some(client) = self.clients.get(index) {
            match pass(&client.channel, Some(service)) {
                Passed::Nothing => index += 1,
                Passed::Done => {
                    self.pending = Some(client.id);
                    let served = self.clients.remove(index);
                    self.clients.push(served);
                    return;
                }
                Passed::NoSource => drop(self.clients.remove(index)),
                Passed::NoTarget => {
                    self.lose_service();
                    return;
                }
            }
        }
    }

    fn lose_service(&mut self) {
        self.service = None;
        self.clients.clear();
        self.pending = None;
    }
}

/// Numeri che nessun programma ha: di chi non c'è più, e del gestore stesso.
const NOBODY: u32 = u32::MAX;
pub(crate) const OWN: u32 = NOBODY - 1;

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

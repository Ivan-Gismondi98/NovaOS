//! Appunti in comune con il computer che ospita NOVA OS in una macchina virtuale. Altrove il driver non c'è, e tutto
//! funziona come se questo modulo non esistesse.

use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_host_text::{MAX_TEXT, MEMORY, PROTOCOL, TEXT, reply, request};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::{CallError, Rights};
use nova_service::read_group;
use nova_window_manager::{ClientId, Outgoing, WindowManager};

use crate::programs::deliver;

/// Dopo questo tempo si incolla ciò che c'è: l'altro computer può non rispondere.
const PATIENCE: Duration = Duration::from_millis(1500);
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Canale verso il driver, che esegue una richiesta alla volta.
struct Driver {
    channel: Channel,
    memory: Mapping,
    /// L'ultima richiesta, se non ha ancora una risposta.
    busy: Option<u32>,
}

/// Programma che attende di incollare.
struct Waiting {
    client: ClientId,
    memory: Mapping,
    until: Duration,
}

#[derive(Default)]
pub(crate) struct Host {
    driver: Option<Driver>,
    /// Il dispositivo esiste, anche se il suo driver non è pronto.
    exists: bool,
    waiting: Vec<Waiting>,
}

impl Host {
    /// Prende il driver appena consegnato, tranne se ce n'è già uno.
    pub(crate) fn connect(&mut self, group: Option<Handle>) {
        let Some(group) = group else {
            return;
        };
        let count = read_group(group, |channel| {
            if self.driver.is_none() {
                self.driver = open(channel);
            }
        });
        self.exists = count > 0;
    }

    pub(crate) fn is_incomplete(&self) -> bool {
        self.exists && self.driver.is_none()
    }

    pub(crate) fn handle(&self) -> Option<&Handle> {
        self.driver.as_ref().map(|driver| &driver.channel.0)
    }

    pub(crate) fn deadline(&self) -> Option<Duration> {
        self.waiting.iter().map(|waiting| waiting.until).min()
    }

    /// Prima di incollare chiede se nell'altro computer è stato copiato qualcosa: il programma riceve gli appunti con
    /// [`Self::update`]. Restituisce la sua memoria se può averli subito.
    pub(crate) fn ask(
        &mut self,
        windows: &WindowManager,
        client: ClientId,
        memory: Mapping,
    ) -> Result<(), Mapping> {
        // Ciò che l'utente ha appena copiato qui è più recente di tutto il resto.
        if windows.has_outgoing() {
            return Err(memory);
        }
        let can_wait = match &mut self.driver {
            Some(driver) if driver.busy.is_none() => driver.send(request::ASK, &[]).is_ok(),
            Some(driver) => driver.busy == Some(request::ASK),
            None => false,
        };
        if !can_wait {
            return Err(memory);
        }
        self.waiting.push(Waiting {
            client,
            memory,
            until: nova_rt::now() + PATIENCE,
        });
        Ok(())
    }

    /// Legge la risposta del driver, serve chi attende e invia ciò che l'utente ha copiato.
    pub(crate) fn update(&mut self, windows: &mut WindowManager) {
        let answer = self.driver.as_mut().map_or(Ok(None), Driver::read);
        let is_answered = match answer {
            Ok(None) => false,
            Ok(Some(None)) => true,
            Ok(Some(Some(text))) => {
                windows.copy_from_outside(text);
                true
            }
            Err(()) => {
                log!("Appunti condivisi interrotti");
                self.driver = None;
                true
            }
        };
        let now = nova_rt::now();
        self.waiting.retain(|waiting| {
            let is_over = is_answered || waiting.until <= now;
            if is_over {
                // Se il programma non segue il protocollo se ne accorge chi legge la prossima richiesta.
                let _ = deliver(windows, waiting.client, &waiting.memory);
            }
            !is_over
        });
        let Some(driver) = self.driver.as_mut().filter(|driver| driver.busy.is_none()) else {
            return;
        };
        let is_sent = match windows.take_outgoing() {
            None => return,
            Some(Outgoing::Private) => driver.send(request::SEEN, &[]),
            Some(Outgoing::Text(text)) => {
                driver.memory.write(TEXT, text);
                driver.send(request::COPY, &(text.len() as u32).to_le_bytes())
            }
        };
        if is_sent.is_err() {
            self.driver = None;
        }
    }
}

/// Consegna al driver la memoria in cui passa il testo. La risposta arriva come le altre.
fn open(channel: Channel) -> Option<Driver> {
    let shared = SharedMemory::new(MEMORY).ok()?;
    let memory = shared.map(true).ok()?;
    let rights = Rights::READ | Rights::WRITE | Rights::TRANSFER;
    let mut message = Message {
        protocol: PROTOCOL,
        kind: request::OPEN,
        handles: [shared.0.duplicate(rights).ok(), None, None, None],
        ..Message::default()
    };
    channel.send(&mut message, NOW).ok()?;
    Some(Driver {
        channel,
        memory,
        busy: Some(request::OPEN),
    })
}

impl Driver {
    fn send(&mut self, kind: u32, data: &[u8]) -> Result<(), CallError> {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        self.channel.send(&mut message, NOW)?;
        self.busy = Some(kind);
        Ok(())
    }

    /// Una risposta, se è arrivata, con il testo dell'altro computer se ce n'è uno nuovo.
    fn read(&mut self) -> Result<Option<Option<Vec<u8>>>, ()> {
        let received = match self.channel.receive(&mut [], NOW) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return Ok(None),
            Err(_) => return Err(()),
        };
        let busy = self.busy.take();
        match (received.protocol, received.kind, busy) {
            (PROTOCOL, reply::TEXT, Some(request::ASK)) => {
                let length = (self.memory.load(0) as usize).min(MAX_TEXT);
                let mut text = vec![0; length];
                self.memory.read(TEXT, &mut text);
                Ok(Some(Some(text)))
            }
            (PROTOCOL, reply::REFUSED, Some(request::OPEN)) => Err(()),
            (PROTOCOL, reply::OPENED, Some(request::OPEN)) => {
                log!("Appunti condivisi con il computer che ospita NOVA OS");
                Ok(Some(None))
            }
            (PROTOCOL, reply::DONE | reply::SAME | reply::REFUSED, Some(_)) => Ok(Some(None)),
            _ => Err(()),
        }
    }
}

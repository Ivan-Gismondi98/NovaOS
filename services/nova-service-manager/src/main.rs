//! Gestore dei servizi: li avvia, li collega tra loro e li riavvia se si interrompono.
//!
//! Non attende mai un singolo servizio: chi è lento o non risponde non deve fermare gli altri. Per
//! questo ogni invio ha scadenza immediata e a ogni giro si legge al massimo un messaggio per
//! servizio.

#![no_std]
#![no_main]

use core::arch::naked_asm;
use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::process::{Outcome, Process, Program};
use nova_supervision::{
    CLIENT, CONNECT, CONNECTED, DEFINE, Definition, ENDED, Failures, MAX_DEFINITION, MAX_NAME,
    PROTOCOL, Restart, UNAVAILABLE,
};

/// Ogni servizio occupa due posti in un'attesa, che ne accetta 16 in tutto.
const MAX_SERVICES: usize = 7;
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Tempo concesso ai servizi per terminare quando il gestore si chiude.
const STOP_TIMEOUT: Duration = Duration::from_secs(1);

macro_rules! log {
    ($($argument:tt)*) => {
        // Il registro serve a capire che cosa è successo: un errore non deve fermare il gestore.
        let _ = nova_rt::log_format(format_args!($($argument)*));
    };
}

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, channel: u64) -> ! {
    let Some(channel) = Handle::from_raw(channel) else {
        panic!("canale iniziale assente");
    };
    let mut manager = Manager {
        owner: Channel(channel),
        services: [const { None }; MAX_SERVICES],
    };
    manager.run();
    manager.stop();
    nova_rt::exit(0)
}

struct Name {
    bytes: [u8; MAX_NAME],
    length: usize,
}

impl Name {
    fn new(name: &str) -> Self {
        let mut bytes = [0; MAX_NAME];
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        Self {
            bytes,
            length: name.len(),
        }
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.length]).unwrap_or_default()
    }
}

struct Service {
    name: Name,
    program: Program,
    restart: Restart,
    pages: u64,
    arguments: [u64; 2],
    failures: Failures,
    state: State,
}

enum State {
    Active {
        process: Process,
        /// Assente se il servizio lo ha chiuso.
        channel: Option<Channel>,
        since: Duration,
    },
    /// Da riavviare a partire dall'istante indicato.
    Paused { until: Duration },
}

struct Manager {
    /// Verso chi ha avviato il gestore.
    owner: Channel,
    services: [Option<Service>; MAX_SERVICES],
}

impl Manager {
    /// Lavora finché chi ha avviato il gestore non chiude il canale.
    fn run(&mut self) {
        loop {
            self.wait();
            if !self.read_definition() {
                return;
            }
            for index in 0..MAX_SERVICES {
                self.check(index);
                self.answer(index);
            }
        }
    }

    /// Attende la prima novità o il prossimo riavvio.
    fn wait(&self) {
        let mut handles = [&self.owner.0; 1 + 2 * MAX_SERVICES];
        let mut count = 1;
        let mut next = None::<Duration>;
        for service in self.services.iter().flatten() {
            match &service.state {
                State::Active {
                    process, channel, ..
                } => {
                    for handle in [Some(&process.0), channel.as_ref().map(|channel| &channel.0)]
                        .into_iter()
                        .flatten()
                    {
                        handles[count] = handle;
                        count += 1;
                    }
                }
                State::Paused { until } => {
                    next = Some(next.map_or(*until, |next| next.min(*until)));
                }
            }
        }
        let timeout = next.map(|next| next.saturating_sub(nova_rt::now()));
        match wait(&handles[..count], timeout) {
            Ok(_) | Err(CallError::TimedOut) => {}
            // Risorsa esaurita per un momento: si riprova tra poco.
            Err(_) => nova_rt::yield_now(),
        }
    }

    /// Legge al massimo una definizione. Falso se il canale è chiuso.
    fn read_definition(&mut self) -> bool {
        let mut buffer = [0; MAX_DEFINITION];
        let received = match self.owner.receive(&mut buffer, NOW) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return true,
            Err(_) => return false,
        };
        let definition = Definition::decode(&buffer[..received.length]);
        let ([Some(program), ..], Some(definition), DEFINE, PROTOCOL) = (
            received.handles,
            definition,
            received.kind,
            received.protocol,
        ) else {
            log!("Definizione non valida, ignorata");
            return true;
        };
        let name = definition.name;
        if self.find(name).is_some() {
            log!("Servizio {name} già definito");
            return true;
        }
        let Some(slot) = self.services.iter_mut().find(|slot| slot.is_none()) else {
            log!("Servizio {name} rifiutato: troppi servizi");
            return true;
        };
        *slot = Some(Service {
            name: Name::new(name),
            program: Program(program),
            restart: definition.restart,
            pages: definition.pages,
            arguments: definition.arguments,
            failures: Failures::default(),
            state: State::Paused {
                until: Duration::ZERO,
            },
        });
        true
    }

    fn find(&self, name: &str) -> Option<&Service> {
        self.services
            .iter()
            .flatten()
            .find(|service| service.name.as_str() == name)
    }

    /// Avvia, riavvia o abbandona un servizio, secondo il suo stato.
    fn check(&mut self, index: usize) {
        let Some(service) = &mut self.services[index] else {
            return;
        };
        let now = nova_rt::now();
        let (failure, active) = match &service.state {
            State::Paused { until } if now < *until => return,
            State::Paused { .. } => match service.start() {
                Ok(state) => {
                    log!("Servizio {} avviato", service.name.as_str());
                    service.state = state;
                    return;
                }
                // Per il gestore equivale a un servizio che si interrompe subito.
                Err(error) => {
                    log!("Servizio {} non avviato: {error:?}", service.name.as_str());
                    (Outcome::Stopped, Duration::ZERO)
                }
            },
            State::Active { process, since, .. } => match process.outcome() {
                Ok(Some(outcome)) => (outcome, now.saturating_sub(*since)),
                _ => return,
            },
        };
        let name = service.name.as_str();
        if failure == Outcome::Exited(0) || service.restart == Restart::Never {
            log!("Servizio {name} terminato: {failure:?}");
        } else if let Some(delay) = service.failures.record(active) {
            log!("Servizio {name} interrotto: {failure:?}, riavvio tra {delay:?}");
            service.state = State::Paused { until: now + delay };
            return;
        } else {
            log!("Servizio {name} abbandonato: {failure:?}");
        }
        if let Some(service) = self.services[index].take() {
            self.report(service.name.as_str(), failure);
        }
    }

    /// Comunica la fine di un servizio a chi ha avviato il gestore.
    fn report(&self, name: &str, outcome: Outcome) {
        let mut data = [0; 8 + MAX_NAME];
        data[..8].copy_from_slice(&outcome.encode().to_le_bytes());
        data[8..8 + name.len()].copy_from_slice(name.as_bytes());
        let mut message = message(ENDED, &data[..8 + name.len()], None);
        if self.owner.send(&mut message, NOW).is_err() {
            log!("Fine di {name} non comunicata");
        }
    }

    /// Risponde al massimo a una richiesta di un servizio.
    fn answer(&mut self, index: usize) {
        let Some(Service {
            state: State::Active { channel, .. },
            ..
        }) = &mut self.services[index]
        else {
            return;
        };
        let Some(client) = channel else {
            return;
        };
        let mut buffer = [0; MAX_NAME];
        let received = match client.receive(&mut buffer, NOW) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return,
            // Chiuso, oppure un messaggio troppo lungo per qualsiasi richiesta: resterebbe in coda
            // per sempre.
            Err(_) => {
                *channel = None;
                return;
            }
        };
        if (received.protocol, received.kind) != (PROTOCOL, CONNECT) {
            return;
        }
        let name = core::str::from_utf8(&buffer[..received.length]).unwrap_or_default();
        let connection = self.connect(name);
        let kind = if connection.is_some() {
            CONNECTED
        } else {
            UNAVAILABLE
        };
        if let Some(Service {
            state:
                State::Active {
                    channel: Some(client),
                    ..
                },
            ..
        }) = &self.services[index]
        {
            // Se la coda è piena il client non legge le risposte: perde questa.
            let _ = client.send(&mut message(kind, &[], connection), NOW);
        }
    }

    /// Crea un canale verso un servizio attivo e ne restituisce il capo per il client.
    fn connect(&self, name: &str) -> Option<Handle> {
        let State::Active {
            channel: Some(service),
            ..
        } = &self.find(name)?.state
        else {
            return None;
        };
        let [near, far] = Channel::pair().ok()?;
        service
            .send(&mut message(CLIENT, &[], Some(far.0)), NOW)
            .ok()?;
        Some(near.0)
    }

    /// Ferma tutti i servizi e ne attende la fine.
    fn stop(&self) {
        let end = nova_rt::now() + STOP_TIMEOUT;
        for service in self.services.iter().flatten() {
            if let State::Active { process, .. } = &service.state {
                let _ = process.stop();
            }
        }
        for service in self.services.iter().flatten() {
            if let State::Active { process, .. } = &service.state {
                let left = end.saturating_sub(nova_rt::now());
                if wait(&[&process.0], Some(left)).is_err() {
                    log!("Servizio {} ancora attivo", service.name.as_str());
                }
            }
        }
    }
}

impl Service {
    fn start(&self) -> Result<State, CallError> {
        let [near, far] = Channel::pair()?;
        let process = self
            .program
            .start(self.pages, self.arguments, Some(far.0))?;
        Ok(State::Active {
            process,
            channel: Some(near),
            since: nova_rt::now(),
        })
    }
}

fn message(kind: u32, data: &[u8], handle: Option<Handle>) -> Message<'_> {
    Message {
        protocol: PROTOCOL,
        kind,
        data,
        handles: [handle, None, None, None],
    }
}

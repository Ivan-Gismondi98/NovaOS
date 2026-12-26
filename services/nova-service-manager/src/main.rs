//! Gestore dei servizi: li avvia secondo le dipendenze dichiarate, li collega tra loro, controlla che
//! rispondano e li riavvia se si interrompono.
//!
//! Non attende mai un singolo servizio: chi è lento o non risponde non deve fermare gli altri. Per
//! questo ogni invio ha scadenza immediata e a ogni giro si legge al massimo un messaggio per
//! servizio.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::arch::naked_asm;
use core::time::Duration;

use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle, Message, Received, wait};
use nova_rt::process::{Launch, Outcome, Process, Program};
use nova_rt::{CallError, MAX_HANDLES};
use nova_service_registry::{Check, MAX_SERVICES, Registry, Step, Verdict};
use nova_supervision::{
    CLIENT, CONNECT, CONNECTED, DEFINE, Definition, ENDED, GIVE, MAX_DEFINITION, MAX_NAME, NEED,
    PING, PONG, PROTOCOL, READY, REFUSED, RENEW, RESOURCES, REST, Refusal, UNAVAILABLE,
};

#[global_allocator]
static HEAP: Heap = Heap::new();

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Tempo concesso in tutto ai servizi per terminare quando il gestore si chiude.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// Tempo per fermarsi dopo la richiesta forzata.
const KILL_TIMEOUT: Duration = Duration::from_secs(1);
/// Attesa prima di riprovare a consegnare un client a un servizio pronto ma con la coda piena.
const RETRY: Duration = Duration::from_millis(10);
/// Client in attesa di servizi non ancora pronti. Ognuno occupa un handle, e un processo ne ha 64.
const MAX_WAITING: usize = 8;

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
        services: Registry::default(),
        waiting: Vec::new(),
    };
    manager.run();
    manager.stop();
    nova_rt::exit(0)
}

/// Come avviare un servizio.
struct Recipe {
    program: Program,
    launch: Launch,
}

impl Recipe {
    fn start(&self, resources: [Option<Handle>; MAX_HANDLES]) -> Result<Running, CallError> {
        let [near, far] = Channel::pair()?;
        if resources.iter().any(Option::is_some) {
            // Parte prima del servizio, che lo troverà nella coda.
            let mut message = Message {
                handles: resources,
                ..message(RESOURCES, &[], None)
            };
            near.send(&mut message, NOW)?;
        }
        let process = self.program.start_with(&self.launch, Some(far.0))?;
        Ok(Running {
            process,
            channel: Some(near),
        })
    }
}

struct Running {
    process: Process,
    /// Assente se il servizio lo ha chiuso o è stato fermato.
    channel: Option<Channel>,
}

impl Running {
    /// Chiede di fermarlo. La fine si vedrà dal suo esito.
    fn stop(&mut self) {
        let _ = self.process.stop();
        self.channel = None;
    }
}

struct Manager {
    /// Verso chi ha avviato il gestore.
    owner: Channel,
    services: Registry<Recipe, Running>,
    /// Client da consegnare appena il servizio che cercano è pronto.
    waiting: Vec<Client>,
}

struct Client {
    target: usize,
    /// Servizio che ha chiesto il canale, o nessuno se è chi ha avviato il gestore.
    origin: Option<usize>,
    channel: Handle,
}

impl Manager {
    /// Lavora finché chi ha avviato il gestore non chiude il canale.
    fn run(&mut self) {
        loop {
            self.wait();
            if !self.answer_owner() {
                return;
            }
            for index in 0..self.services.count() {
                self.answer(index);
                self.check(index);
            }
            self.start_services();
            self.deliver_clients();
        }
    }

    /// Attende la prima novità o la prossima scadenza.
    fn wait(&self) {
        let mut handles = [&self.owner.0; 1 + MAX_SERVICES];
        let mut count = 1;
        for index in 0..self.services.count() {
            if let Some(running) = self.services.running(index) {
                // Alla fine del processo si chiude anche il canale.
                let channel = running.channel.as_ref().map(|channel| &channel.0);
                handles[count] = channel.unwrap_or(&running.process.0);
                count += 1;
            }
        }
        let deadline = self.services.deadline();
        let mut timeout = deadline.map(|deadline| deadline.saturating_sub(nova_rt::now()));
        let mut targets = self.waiting.iter().map(|client| client.target);
        if targets.any(|target| self.services.is_ready(target)) {
            timeout = Some(timeout.map_or(RETRY, |timeout| timeout.min(RETRY)));
        }
        match wait(&handles[..count], timeout) {
            Ok(_) | Err(CallError::TimedOut) => {}
            // Risorsa esaurita per un momento: si riprova tra poco.
            Err(_) => nova_rt::yield_now(),
        }
    }

    /// Legge al massimo un messaggio di chi ha avviato il gestore. Falso se il canale è chiuso.
    fn answer_owner(&mut self) -> bool {
        let mut buffer = [0; MAX_DEFINITION];
        let received = match self.owner.receive(&mut buffer, NOW) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return true,
            Err(_) => return false,
        };
        let data = &buffer[..received.length];
        match (received.protocol, received.kind) {
            (PROTOCOL, DEFINE) => self.define(data, received.handles),
            (PROTOCOL, GIVE) => self.prepare(data, received.handles),
            (PROTOCOL, CONNECT) => {
                let target = find(&self.services, data);
                let (kind, handle) = self.connect(None, target);
                // Se la coda è piena chi ha chiesto non legge le risposte: perde questa.
                let _ = self.owner.send(&mut message(kind, &[], handle), NOW);
            }
            _ => {
                log!("Richiesta non valida, ignorata");
            }
        }
        true
    }

    fn define(&mut self, data: &[u8], handles: [Option<Handle>; MAX_HANDLES]) {
        let definition = Definition::decode(data);
        let result = match (&definition, handles) {
            (Some(definition), [Some(program), None, None, None]) => {
                let recipe = Recipe {
                    program: Program(program),
                    launch: Launch {
                        pages: definition.pages,
                        stack_pages: definition.stack_pages,
                        arguments: definition.arguments,
                        limits: definition.limits,
                        ..Launch::ORDINARY
                    },
                };
                self.services.define(definition, recipe)
            }
            _ => Err(Refusal::Invalid),
        };
        let Err(refusal) = result else {
            return;
        };
        let name = definition.map_or("", |definition| definition.name);
        log!("Servizio \"{name}\" rifiutato: {refusal:?}");
        let mut data = [refusal as u8; 1 + MAX_NAME];
        data[1..1 + name.len()].copy_from_slice(name.as_bytes());
        let mut answer = message(REFUSED, &data[..1 + name.len()], None);
        let _ = self.owner.send(&mut answer, NOW);
    }

    /// Avvia un servizio che attendeva le risorse.
    fn prepare(&mut self, name: &[u8], resources: [Option<Handle>; MAX_HANDLES]) {
        let index = find(&self.services, name);
        match index.filter(|index| self.services.is_preparing(*index)) {
            Some(index) if resources.iter().any(Option::is_some) => self.start(index, resources),
            Some(index) => {
                log!("Risorse di {} assenti", self.services.name(index));
                self.end(index, Outcome::Stopped);
            }
            // Le ha chieste un servizio in corso; se nel frattempo è finito non servono più.
            None => {
                let running = index.and_then(|index| self.services.running(index));
                if let Some(channel) = running.and_then(|running| running.channel.as_ref()) {
                    let mut message = Message {
                        handles: resources,
                        ..message(RESOURCES, &[], None)
                    };
                    let _ = channel.send(&mut message, NOW);
                }
            }
        }
    }

    /// Esegue tutto ciò che si può fare adesso.
    fn start_services(&mut self) {
        while let Some(step) = self.services.step(nova_rt::now()) {
            match step {
                Step::Start(index) => self.start(index, [const { None }; MAX_HANDLES]),
                Step::Prepare(index) => {
                    let name = self.services.name(index).as_bytes();
                    // Se la richiesta non parte, scadrà.
                    let _ = self.owner.send(&mut message(NEED, name, None), NOW);
                }
                Step::Unprepared(index) => {
                    log!("Risorse di {} non arrivate", self.services.name(index));
                    self.end(index, Outcome::Stopped);
                }
                Step::Orphan(index) => {
                    let name = self.services.name(index);
                    log!("Servizio {name} abbandonato: manca una dipendenza");
                    self.report(index, Outcome::Stopped);
                }
            }
        }
    }

    fn start(&mut self, index: usize, resources: [Option<Handle>; MAX_HANDLES]) {
        match self.services.program(index).start(resources) {
            Ok(running) => {
                log!("Servizio {} avviato", self.services.name(index));
                self.services.started(index, running, nova_rt::now());
            }
            // Equivale a un servizio che si interrompe subito.
            Err(error) => {
                log!(
                    "Servizio {} non avviato: {error:?}",
                    self.services.name(index)
                );
                self.end(index, Outcome::Stopped);
            }
        }
    }

    /// Controlla che un servizio sia attivo e risponda.
    fn check(&mut self, index: usize) {
        let Some(running) = self.services.running(index) else {
            return;
        };
        if let Ok(Some(outcome)) = running.process.outcome() {
            self.end(index, outcome);
            return;
        }
        let check = self.services.check(index, nova_rt::now());
        if check == Check::Silent {
            log!(
                "Servizio {} fermato: non risponde",
                self.services.name(index)
            );
        }
        let Some(running) = self.services.running_mut(index) else {
            return;
        };
        match (check, &running.channel) {
            (Check::Ask, Some(channel)) => {
                // Una coda piena ha lo stesso effetto di una mancata risposta.
                let _ = channel.send(&mut message(PING, &[], None), NOW);
            }
            (Check::Silent, _) => running.stop(),
            _ => {}
        }
    }

    /// Decide che cosa fare di un servizio finito.
    fn end(&mut self, index: usize, outcome: Outcome) {
        let is_success = outcome == Outcome::Exited(0);
        let verdict = self.services.ended(index, is_success, nova_rt::now());
        let name = self.services.name(index);
        match verdict {
            Verdict::Idle => {
                log!("Servizio {name} a riposo");
                // Chi è arrivato mentre si fermava lo fa ripartire.
                if self.waiting.iter().any(|client| client.target == index) {
                    self.services.request(index);
                }
            }
            Verdict::Retry(delay) => {
                log!("Servizio {name} interrotto: {outcome:?}, riavvio tra {delay:?}");
            }
            Verdict::Completed => {
                log!("Servizio {name} terminato");
                self.report(index, outcome);
            }
            Verdict::Abandoned => {
                log!("Servizio {name} abbandonato: {outcome:?}");
                self.report(index, outcome);
            }
        }
    }

    /// Comunica la fine di un servizio a chi ha avviato il gestore e a chi lo attendeva.
    fn report(&mut self, index: usize, outcome: Outcome) {
        // I canali si chiudono.
        self.waiting.retain(|client| client.target != index);
        let name = self.services.name(index);
        let mut data = [0; 8 + MAX_NAME];
        data[..8].copy_from_slice(&outcome.encode().to_le_bytes());
        data[8..8 + name.len()].copy_from_slice(name.as_bytes());
        let mut message = message(ENDED, &data[..8 + name.len()], None);
        if self.owner.send(&mut message, NOW).is_err() {
            log!("Fine di {name} non comunicata");
        }
    }

    /// Legge al massimo un messaggio di un servizio.
    fn answer(&mut self, index: usize) {
        let Some(running) = self.services.running(index) else {
            return;
        };
        let Some(channel) = &running.channel else {
            return;
        };
        let mut buffer = [0; MAX_NAME];
        let received = match channel.receive(&mut buffer, NOW) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return,
            // Chiuso, oppure un messaggio troppo lungo per qualsiasi richiesta: resterebbe in coda
            // per sempre.
            Err(_) => {
                self.close(index);
                return;
            }
        };
        let Received { protocol, kind, .. } = received;
        match (protocol, kind) {
            (PROTOCOL, READY) => {
                if self.services.set_ready(index, nova_rt::now()) {
                    log!("Servizio {} pronto", self.services.name(index));
                }
            }
            (PROTOCOL, PONG) => self.services.set_alive(index),
            // Senza canale nessun client può più raggiungerlo: chi arriva attende il prossimo avvio.
            (PROTOCOL, REST) if self.services.is_on_demand(index) => {
                self.close(index);
            }
            (PROTOCOL, RENEW) if self.services.has_resources(index) => {
                let name = self.services.name(index).as_bytes();
                // Se la richiesta non parte, il servizio la ripeterà.
                let _ = self.owner.send(&mut message(RENEW, name, None), NOW);
            }
            (PROTOCOL, CONNECT) => {
                let target = find(&self.services, &buffer[..received.length]);
                let target = target.filter(|target| self.services.may_use(index, *target));
                let (kind, handle) = self.connect(Some(index), target);
                let running = self.services.running(index);
                if let Some(channel) = running.and_then(|running| running.channel.as_ref()) {
                    // Se la coda è piena il client non legge le risposte: perde questa.
                    let _ = channel.send(&mut message(kind, &[], handle), NOW);
                }
            }
            _ => {}
        }
    }

    /// Chiude il canale verso un servizio, che ora deve terminare.
    fn close(&mut self, index: usize) {
        if let Some(running) = self.services.running_mut(index) {
            running.channel = None;
        }
        self.services.set_closed(index, nova_rt::now());
    }

    /// Crea un canale verso un servizio, che parte se è fermo. Restituisce la risposta per il client.
    fn connect(&mut self, origin: Option<usize>, target: Option<usize>) -> (u32, Option<Handle>) {
        let Some(target) = target else {
            return (UNAVAILABLE, None);
        };
        if self.waiting.len() == MAX_WAITING || !self.services.request(target) {
            return (UNAVAILABLE, None);
        }
        let Ok([near, far]) = Channel::pair() else {
            return (UNAVAILABLE, None);
        };
        self.waiting.push(Client {
            target,
            origin,
            channel: far.0,
        });
        (CONNECTED, Some(near.0))
    }

    /// Consegna i client ai servizi pronti.
    fn deliver_clients(&mut self) {
        let mut index = 0;
        while let Some(Client { target, origin, .. }) = self.waiting.get(index) {
            let running = self.services.running(*target);
            let channel = running.and_then(|running| running.channel.as_ref());
            let Some(channel) = channel.filter(|_| self.services.is_ready(*target)) else {
                index += 1;
                continue;
            };
            let name = origin.map_or("", |origin| self.services.name(origin));
            let client = self.waiting.remove(index);
            let mut message = message(CLIENT, name.as_bytes(), Some(client.channel));
            if channel.send(&mut message, NOW).is_err()
                && let [Some(channel), ..] = message.handles
            {
                // Coda piena: si riprova al prossimo giro.
                self.waiting.insert(index, Client { channel, ..client });
                index += 1;
            }
        }
    }

    /// Fa concludere i servizi nell'ordine inverso alle definizioni: chi dipende da un altro finisce
    /// prima di lui.
    fn stop(&mut self) {
        self.waiting.clear();
        let end = nova_rt::now() + STOP_TIMEOUT;
        for index in (0..self.services.count()).rev() {
            let Some(running) = self.services.running_mut(index) else {
                continue;
            };
            // Per un servizio la chiusura del canale è la richiesta di terminare.
            running.channel = None;
            let left = end.saturating_sub(nova_rt::now());
            if wait(&[&running.process.0], Some(left)).is_ok() {
                continue;
            }
            running.stop();
            let _ = wait(&[&running.process.0], Some(KILL_TIMEOUT));
            log!(
                "Servizio {} fermato: non termina",
                self.services.name(index)
            );
        }
    }
}

fn find(services: &Registry<Recipe, Running>, name: &[u8]) -> Option<usize> {
    services.find(core::str::from_utf8(name).ok()?)
}

fn message(kind: u32, data: &[u8], handle: Option<Handle>) -> Message<'_> {
    Message {
        protocol: PROTOCOL,
        kind,
        data,
        handles: [handle, None, None, None],
    }
}

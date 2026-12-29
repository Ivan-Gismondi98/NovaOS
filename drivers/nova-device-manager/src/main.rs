//! Gestore dei dispositivi: sceglie un driver per ogni dispositivo, lo avvia con le sole risorse
//! dichiarate, controlla che risponda e lo riavvia se si interrompe.
//!
//! Non contiene driver e non usa i dispositivi: ne legge l'identità e ne cede l'uso. Non attende mai
//! un singolo driver, così uno bloccato non ferma gli altri.

#![no_std]
#![no_main]

use core::arch::naked_asm;
use core::fmt;
use core::time::Duration;

use nova_driver_manifest::{
    ABANDONED, ADD_DEVICE, ADD_DRIVER, ADDED, Addition, CLIENT, CONNECT, CONNECT_FIXED, CONNECTED,
    DEVICE, Identity, MAX_MANIFEST, MAX_NAME, Manifest, PING, PONG, PROTOCOL, READY, RELEASE,
    REMOVED, RESUME, SUSPEND, SUSPENDED, UNAVAILABLE,
};
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Handle, Message, Received, wait};
use nova_rt::process::{Launch, Limits, Outcome, Priority, Process, Program};
use nova_rt::{CallError, MAX_WAIT, Rights};
use nova_supervision::Failures;

/// Ogni driver attivo occupa due posti in un'attesa, che ne accetta [`MAX_WAIT`], e ogni dispositivo uno.
const MAX_ACTIVE: usize = 16;
/// Un portatile presenta più di 20 dispositivi, quasi tutti senza driver: componenti del processore e della scheda madre.
const MAX_DEVICES: usize = 64;
const MAX_DRIVERS: usize = 12;
const _: () = assert!(1 + 2 * MAX_ACTIVE + MAX_DEVICES <= MAX_WAIT);
const ARGUMENTS_SIZE: usize = 16;
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Tempo concesso ai driver per terminare da soli quando il gestore si chiude. Comprende il ripristino dei
/// dispositivi.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// Lo stesso, dopo averli fermati.
const STOP_TIMEOUT: Duration = Duration::from_secs(3);
/// Tempo concesso a un driver per lasciare un dispositivo che viene tolto. Il kernel ne concede il doppio al gestore.
const LEAVE_TIMEOUT: Duration = Duration::from_secs(5);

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
        drivers: [const { None }; MAX_DRIVERS],
        devices: [const { None }; MAX_DEVICES],
        rest: Rest::Awake,
    };
    manager.run();
    manager.stop();
    nova_rt::exit(0)
}

/// Driver disponibile.
struct Entry {
    program: Program,
    arguments: [u64; 2],
    manifest: [u8; MAX_MANIFEST],
    length: usize,
}

impl Entry {
    fn manifest(&self) -> Manifest<'_> {
        match Manifest::decode(&self.manifest[..self.length]) {
            Some(manifest) => manifest,
            // Controllata prima di conservarla.
            None => panic!("dichiarazione alterata"),
        }
    }
}

struct Managed {
    /// Con cui lo indica chi lo ha affidato.
    number: u32,
    device: Device,
    identity: Identity,
    state: State,
    failures: Failures,
    /// Affidato in seguito: chi lo ha fatto vuole sapere quando il suo driver è pronto, anche dopo un'interruzione.
    is_late: bool,
    /// Il suo driver è già stato pronto almeno una volta.
    is_known: bool,
    presence: Presence,
    /// Client lasciati dal driver prima della sospensione, per quello che lo sostituirà.
    clients: Option<Channel>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Presence {
    /// Il kernel può avvisare che viene tolto.
    Watched,
    /// L'handle non permette di saperlo.
    Unknown,
    /// Va lasciato: dopo questo istante il driver si ferma a forza.
    Leaving(Duration),
}

enum State {
    /// Nessun driver adatto, oppure troppi driver attivi.
    Idle,
    Active(Active),
    /// Da riavviare a partire dall'istante indicato.
    Paused {
        driver: usize,
        until: Duration,
    },
    /// Il driver si interrompe sempre.
    Abandoned,
}

struct Active {
    driver: usize,
    process: Process,
    /// Assente se il driver lo ha chiuso o è stato fermato.
    channel: Option<Channel>,
    since: Duration,
    ready: bool,
    /// Chi ha affidato il dispositivo lo sa.
    is_announced: bool,
    /// Limite per la risposta attesa.
    answer_by: Option<Duration>,
    next_check: Duration,
}

struct Manager {
    /// Verso chi ha avviato il gestore.
    owner: Channel,
    drivers: [Option<Entry>; MAX_DRIVERS],
    devices: [Option<Managed>; MAX_DEVICES],
    rest: Rest,
}

/// Sospensione del computer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rest {
    Awake,
    /// I driver stanno lasciando i dispositivi: dopo questo istante si fermano a forza.
    Leaving(Duration),
    /// Nessun driver è in esecuzione, e non ne parte nessuno.
    Ready,
}

impl fmt::Display for Managed {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Identity { vendor, device, .. } = self.identity;
        write!(formatter, "{vendor:04x}:{device:04x}")
    }
}

impl Managed {
    /// Chiede al driver di lasciare il dispositivo, che poi viene dimenticato.
    fn release(&mut self, now: Duration) {
        if matches!(self.presence, Presence::Leaving(_)) {
            return;
        }
        log!("Dispositivo {self} da lasciare");
        self.presence = Presence::Leaving(now + LEAVE_TIMEOUT);
        if let State::Active(active) = &mut self.state {
            // Il driver lascia il dispositivo in ordine e termina.
            active.channel = None;
            active.ready = false;
        }
    }
}

impl Manager {
    /// Lavora finché chi ha avviato il gestore non chiude il canale.
    fn run(&mut self) {
        loop {
            self.wait();
            if !self.answer_owner() {
                return;
            }
            self.assign();
            for index in 0..MAX_DEVICES {
                self.check(index);
            }
            self.rest();
        }
    }

    /// Chiede a tutti i driver di lasciare il dispositivo, perché il computer sta per sospendersi.
    fn suspend(&mut self) {
        if self.rest != Rest::Awake {
            return;
        }
        for managed in self.devices.iter_mut().flatten() {
            let State::Active(active) = &mut managed.state else {
                continue;
            };
            active.ready = false;
            // Senza canale si sta già fermando. Chiudendolo, anche un driver che non riceve la richiesta termina.
            if let (Some(channel), Ok([near, far])) = (active.channel.take(), Channel::pair())
                && channel
                    .send(&mut message(SUSPEND, Some(far.0)), NOW)
                    .is_ok()
            {
                managed.clients = Some(near);
            }
        }
        self.rest = Rest::Leaving(nova_rt::now() + LEAVE_TIMEOUT);
    }

    /// Durante la sospensione avvisa quando non resta nessun driver in esecuzione.
    fn rest(&mut self) {
        let Rest::Leaving(limit) = self.rest else {
            return;
        };
        let now = nova_rt::now();
        let mut is_empty = true;
        for managed in self.devices.iter_mut().flatten() {
            if let State::Active(active) = &mut managed.state {
                is_empty = false;
                if now >= limit {
                    log!("Driver fermato: non lascia il dispositivo prima della sospensione");
                    active.stop();
                }
            }
        }
        if is_empty {
            self.rest = Rest::Ready;
            let _ = self.owner.send(&mut message(SUSPENDED, None), NOW);
        } else if now >= limit {
            self.rest = Rest::Leaving(now + STOP_TIMEOUT);
        }
    }

    /// Attende la prima novità, la prossima scadenza o il prossimo riavvio.
    fn wait(&self) {
        let mut handles = [&self.owner.0; 1 + 2 * MAX_ACTIVE + MAX_DEVICES];
        let mut count = 1;
        let mut next = match self.rest {
            Rest::Leaving(limit) => limit,
            Rest::Awake | Rest::Ready => Duration::MAX,
        };
        for managed in self.devices.iter().flatten() {
            match managed.presence {
                Presence::Watched => {
                    handles[count] = &managed.device.0;
                    count += 1;
                }
                Presence::Leaving(limit) => next = next.min(limit),
                Presence::Unknown => {}
            }
            match &managed.state {
                State::Active(active) => {
                    let channel = active.channel.as_ref().map(|channel| &channel.0);
                    for handle in [Some(&active.process.0), channel].into_iter().flatten() {
                        handles[count] = handle;
                        count += 1;
                    }
                    if channel.is_some() {
                        next = next.min(active.answer_by.unwrap_or(active.next_check));
                    }
                }
                State::Paused { until, .. } if self.rest == Rest::Awake => {
                    next = next.min(*until);
                }
                State::Paused { .. } | State::Idle | State::Abandoned => {}
            }
        }
        let timeout = (next != Duration::MAX).then(|| next.saturating_sub(nova_rt::now()));
        match wait(&handles[..count], timeout) {
            Ok(_) | Err(CallError::TimedOut) => {}
            // Risorsa esaurita per un momento: si riprova tra poco.
            Err(_) => nova_rt::yield_now(),
        }
    }

    /// Esegue al massimo una richiesta. Falso se il canale è chiuso.
    fn answer_owner(&mut self) -> bool {
        let mut buffer = [0; ARGUMENTS_SIZE + MAX_MANIFEST];
        let received = match self.owner.receive(&mut buffer, NOW) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return true,
            Err(_) => return false,
        };
        let data = &buffer[..received.length];
        let Received {
            protocol,
            kind,
            handles: [handle, ..],
            ..
        } = received;
        match (protocol, kind, handle) {
            (PROTOCOL, ADD_DEVICE, Some(device)) => match Addition::decode(data) {
                Some(addition) => self.add_device(Device(device), addition),
                None => {
                    log!("Dispositivo senza numero, ignorato");
                }
            },
            (PROTOCOL, RELEASE, None) => {
                let number = data.try_into().map(u32::from_le_bytes).ok();
                let mut devices = self.devices.iter_mut().flatten();
                let managed = devices.find(|managed| Some(managed.number) == number);
                match (managed, number) {
                    (Some(managed), _) => managed.release(nova_rt::now()),
                    // Non lo ha accettato, o è appena stato tolto.
                    (None, Some(number)) => {
                        report(&self.owner, REMOVED, join([0, number]), "", None);
                    }
                    (None, None) => {}
                }
            }
            (PROTOCOL, ADD_DRIVER, Some(program)) => self.add_driver(Program(program), data),
            (PROTOCOL, CONNECT | CONNECT_FIXED, _) => self.connect(data, kind == CONNECT),
            (PROTOCOL, SUSPEND, None) => self.suspend(),
            (PROTOCOL, RESUME, None) => self.rest = Rest::Awake,
            _ => {
                log!("Richiesta non valida, ignorata");
            }
        }
        true
    }

    fn add_device(&mut self, device: Device, Addition { number, is_late }: Addition) {
        let identity = device
            .read_configuration(0)
            .and_then(|first| Ok((first, device.read_configuration(8)?)));
        let Ok((identifiers, class)) = identity else {
            log!("Dispositivo non leggibile, ignorato");
            return;
        };
        let Some(slot) = self.devices.iter_mut().find(|slot| slot.is_none()) else {
            log!("Dispositivo rifiutato: sono troppi");
            return;
        };
        // Un'attesa rifiutata non deve ripetersi a ogni giro.
        let presence = match wait(&[&device.0], NOW) {
            Ok(_) | Err(CallError::TimedOut) => Presence::Watched,
            Err(_) => Presence::Unknown,
        };
        *slot = Some(Managed {
            number,
            device,
            is_late,
            is_known: false,
            presence,
            clients: None,
            identity: Identity::from_configuration(identifiers, class),
            state: State::Idle,
            failures: Failures::default(),
        });
    }

    fn add_driver(&mut self, program: Program, data: &[u8]) {
        let decoded = data
            .split_first_chunk::<ARGUMENTS_SIZE>()
            .and_then(|(arguments, manifest)| Some((arguments, Manifest::decode(manifest)?)));
        let Some((arguments, manifest)) = decoded else {
            log!("Dichiarazione non valida, driver ignorato");
            return;
        };
        let name = manifest.name;
        if let Err(reason) = manifest.check() {
            log!("Driver {name} non utilizzabile: {reason:?}");
            return;
        }
        let mut known = self.drivers.iter().flatten();
        if known.any(|entry| entry.manifest().name == name) {
            log!("Driver {name} già presente");
            return;
        }
        let Some(slot) = self.drivers.iter_mut().find(|slot| slot.is_none()) else {
            log!("Driver {name} rifiutato: sono troppi");
            return;
        };
        let data = &data[ARGUMENTS_SIZE..];
        let mut copy = [0; MAX_MANIFEST];
        copy[..data.len()].copy_from_slice(data);
        let (words, _) = arguments.as_chunks::<8>();
        *slot = Some(Entry {
            program,
            arguments: [u64::from_le_bytes(words[0]), u64::from_le_bytes(words[1])],
            manifest: copy,
            length: data.len(),
        });
    }

    /// Risponde con un canale verso uno dei driver pronti con il nome indicato. Senza `with_late` ignora i dispositivi
    /// collegati a computer acceso.
    fn connect(&mut self, data: &[u8], with_late: bool) {
        let (skipped, name) = data.split_first().unwrap_or((&0, &[]));
        let mut left = *skipped;
        let connection = self.devices.iter().flatten().find_map(|managed| {
            let State::Active(active) = &managed.state else {
                return None;
            };
            let entry = self.drivers[active.driver].as_ref()?;
            let is_wanted = active.ready && (with_late || !managed.is_late);
            if !is_wanted || entry.manifest().name.as_bytes() != name {
                return None;
            }
            if left > 0 {
                left -= 1;
                return None;
            }
            Some((managed.number, active.connect()?))
        });
        let kind = if connection.is_some() {
            CONNECTED
        } else {
            UNAVAILABLE
        };
        // Se la coda è piena il client non legge le risposte: perde questa.
        let (number, client) = connection.unzip();
        let number = number.unwrap_or(0).to_le_bytes();
        let mut answer = Message {
            data: &number,
            ..message(kind, client)
        };
        let _ = self.owner.send(&mut answer, NOW);
    }

    /// Sceglie il driver più adatto per i dispositivi che ne sono privi.
    fn assign(&mut self) {
        let is_used =
            |managed: &&Managed| matches!(managed.state, State::Active(_) | State::Paused { .. });
        let mut used = self.devices.iter().flatten().filter(is_used).count();
        for managed in self.devices.iter_mut().flatten() {
            if !matches!(managed.state, State::Idle) || used == MAX_ACTIVE {
                continue;
            }
            let best = self
                .drivers
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    let manifest = entry.as_ref()?.manifest();
                    Some((manifest.suitability(managed.identity)?, index))
                })
                // A parità di precisione vale il primo aggiunto.
                .max_by_key(|(score, index)| (*score, MAX_DRIVERS - index));
            if let Some((_, driver)) = best {
                managed.state = State::Paused {
                    driver,
                    until: Duration::ZERO,
                };
                used += 1;
            }
        }
    }

    /// Avvia, controlla, riavvia o abbandona il driver di un dispositivo.
    fn check(&mut self, index: usize) {
        let Some(managed) = &mut self.devices[index] else {
            return;
        };
        let now = nova_rt::now();
        if managed.presence == Presence::Watched && wait(&[&managed.device.0], NOW).is_ok() {
            managed.release(now);
        }
        if let Presence::Leaving(limit) = managed.presence {
            self.leave(index, limit, now);
            return;
        }
        let driver = match managed.state {
            State::Idle | State::Abandoned => return,
            State::Paused { driver, .. } | State::Active(Active { driver, .. }) => driver,
        };
        let Some(entry) = &self.drivers[driver] else {
            return;
        };
        let manifest = entry.manifest();
        let name = manifest.name;
        let (outcome, active) = match &mut managed.state {
            State::Idle | State::Abandoned => return,
            State::Paused { .. } if self.rest != Rest::Awake => return,
            State::Paused { until, .. } if now < *until => return,
            State::Paused { .. } => match start_driver(entry, driver, managed) {
                Ok(active) => {
                    log!("Driver {name} avviato per {managed}");
                    managed.state = State::Active(active);
                    return;
                }
                // Equivale a un driver che si interrompe subito.
                Err(error) => {
                    log!("Driver {name} non avviato: {error:?}");
                    (Outcome::Stopped, Duration::ZERO)
                }
            },
            State::Active(active) => match active.process.outcome() {
                Ok(Some(outcome)) => (outcome, now.saturating_sub(active.since)),
                _ => {
                    active.supervise(&manifest, now);
                    if active.ready && managed.is_late && !active.is_announced {
                        active.is_announced = true;
                        let is_known = core::mem::replace(&mut managed.is_known, true);
                        let client = active.connect();
                        let numbers = [is_known.into(), managed.number];
                        report(&self.owner, ADDED, join(numbers), name, client);
                    }
                    return;
                }
            },
        };

        // Il dispositivo non deve restare raggiungibile da ciò che il driver ha ceduto ad altri.
        let _ = managed.device.0.revoke_derived();
        if self.rest != Rest::Awake {
            if outcome != Outcome::Exited(0) {
                log!("Driver {name} interrotto prima della sospensione: {outcome:?}");
            }
            managed.state = State::Paused {
                driver,
                until: Duration::ZERO,
            };
            return;
        }
        if let Some(delay) = managed.failures.record(active) {
            log!("Driver {name} interrotto: {outcome:?}, riavvio tra {delay:?}");
            managed.state = State::Paused {
                driver,
                until: now + delay,
            };
            return;
        }
        log!("Driver {name} abbandonato per {managed}: {outcome:?}");
        managed.state = State::Abandoned;
        report(&self.owner, ABANDONED, outcome.encode(), name, None);
    }

    /// Attende la fine del driver di un dispositivo da lasciare, poi dimentica il dispositivo.
    fn leave(&mut self, index: usize, limit: Duration, now: Duration) {
        let Some(managed) = &mut self.devices[index] else {
            return;
        };
        let driver = match &mut managed.state {
            State::Active(active) => {
                if !matches!(active.process.outcome(), Ok(Some(_))) {
                    if now >= limit {
                        log!("Driver di {managed} fermato: non lascia il dispositivo");
                        if let State::Active(active) = &mut managed.state {
                            active.stop();
                        }
                        managed.presence = Presence::Leaving(now + STOP_TIMEOUT);
                    }
                    return;
                }
                Some(active.driver)
            }
            State::Paused { driver, .. } => Some(*driver),
            State::Idle | State::Abandoned => None,
        };
        log!("Dispositivo {managed} tolto");
        // L'uso finisce quando nessuno ha più handle verso il dispositivo, nemmeno derivati.
        let _ = managed.device.0.revoke_derived();
        let number = managed.number;
        self.devices[index] = None;
        let entry = driver.and_then(|driver| self.drivers[driver].as_ref());
        let name = entry.map_or("", |entry| entry.manifest().name);
        report(&self.owner, REMOVED, join([0, number]), name, None);
    }

    /// Ferma tutti i driver e ne attende la fine. Prima chiude i canali, così ognuno può lasciare il
    /// dispositivo in ordine; dopo [`CLOSE_TIMEOUT`] ferma quelli rimasti.
    fn stop(&mut self) {
        for managed in self.devices.iter_mut().flatten() {
            if let State::Active(active) = &mut managed.state {
                active.channel = None;
            }
        }
        let active = || {
            let states = self.devices.iter().flatten().map(|managed| &managed.state);
            states.filter_map(|state| match state {
                State::Active(active) => Some(active),
                _ => None,
            })
        };
        let wait_all = |timeout| {
            let end = nova_rt::now() + timeout;
            active().all(|active| {
                let left = end.saturating_sub(nova_rt::now());
                wait(&[&active.process.0], Some(left)).is_ok()
            })
        };
        if wait_all(CLOSE_TIMEOUT) {
            return;
        }
        for active in active() {
            let _ = active.process.stop();
        }
        if !wait_all(STOP_TIMEOUT) {
            log!("Un driver è ancora attivo");
        }
    }
}

fn start_driver(entry: &Entry, driver: usize, managed: &mut Managed) -> Result<Active, CallError> {
    let manifest = entry.manifest();
    // TRANSFER serve a consegnare l'handle: se il driver lo cede, la revoca lo raggiunge.
    let rights = if manifest.memory_access {
        Rights::OPEN | Rights::USE_MEMORY
    } else {
        Rights::OPEN
    };
    let device = managed.device.0.duplicate(rights | Rights::TRANSFER)?;
    let [near, far] = Channel::pair()?;
    // Il messaggio parte prima del driver: lo troverà nella coda.
    let clients = managed.clients.take().map(|clients| clients.0);
    let mut first = Message {
        handles: [Some(device), clients, None, None],
        ..message(DEVICE, None)
    };
    near.send(&mut first, NOW)?;
    let launch = Launch {
        pages: manifest.pages.into(),
        arguments: entry.arguments,
        limits: Limits {
            priority: if manifest.is_realtime {
                Priority::Realtime
            } else {
                Priority::Inherited
            },
            ..Limits::NONE
        },
        ..Launch::ORDINARY
    };
    let process = entry.program.start_with(&launch, Some(far.0))?;
    let now = nova_rt::now();
    Ok(Active {
        driver,
        process,
        channel: Some(near),
        since: now,
        ready: false,
        is_announced: false,
        answer_by: Some(now + manifest.response_time()),
        next_check: Duration::MAX,
    })
}

impl Active {
    /// Canale nuovo verso il driver. `None` se si sta fermando o ha troppe richieste in coda.
    fn connect(&self) -> Option<Handle> {
        let channel = self.channel.as_ref()?;
        let [near, far] = Channel::pair().ok()?;
        channel.send(&mut message(CLIENT, Some(far.0)), NOW).ok()?;
        Some(near.0)
    }

    /// Legge al massimo una risposta e controlla le scadenze.
    fn supervise(&mut self, manifest: &Manifest<'_>, now: Duration) {
        let Some(channel) = &self.channel else {
            return;
        };
        let limit = manifest.response_time();
        let name = manifest.name;
        match channel.receive(&mut [], NOW) {
            Ok(received) => match (received.protocol, received.kind) {
                (PROTOCOL, READY) if !self.ready => {
                    log!("Driver {name} pronto");
                    self.ready = true;
                    self.answer_by = None;
                    self.next_check = now + limit;
                }
                (PROTOCOL, PONG) if self.ready => self.answer_by = None,
                _ => {}
            },
            Err(CallError::TimedOut) => {}
            // Senza canale il driver non si può più controllare.
            Err(_) => {
                self.stop();
                return;
            }
        }
        if self.answer_by.is_some_and(|limit| now >= limit) {
            log!("Driver {name} fermato: non risponde");
            self.stop();
        } else if self.answer_by.is_none() && now >= self.next_check {
            // Una coda piena ha lo stesso effetto di una mancata risposta.
            let _ = channel.send(&mut message(PING, None), NOW);
            self.answer_by = Some(now + limit);
            self.next_check = now + 2 * limit;
        }
    }

    /// Chiede di fermarlo. La fine si vedrà dal suo esito.
    fn stop(&mut self) {
        let _ = self.process.stop();
        self.channel = None;
        self.ready = false;
    }
}

/// Due numeri da quattro byte in uno solo, nell'ordine in cui si inviano.
fn join([first, second]: [u32; 2]) -> u64 {
    u64::from(second) << 32 | u64::from(first)
}

/// Avvisa chi ha avviato il gestore, che può non leggere.
fn report(owner: &Channel, kind: u32, number: u64, name: &str, client: Option<Handle>) {
    let mut data = [0; 8 + MAX_NAME];
    let length = 8 + name.len();
    data[..8].copy_from_slice(&number.to_le_bytes());
    data[8..length].copy_from_slice(name.as_bytes());
    let mut report = Message {
        data: &data[..length],
        ..message(kind, client)
    };
    if owner.send(&mut report, NOW).is_err() {
        log!("Avviso {kind} su {name} non inviato");
    }
}

fn message(kind: u32, handle: Option<Handle>) -> Message<'static> {
    Message {
        protocol: PROTOCOL,
        kind,
        data: &[],
        handles: [handle, None, None, None],
    }
}

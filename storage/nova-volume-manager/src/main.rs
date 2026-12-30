//! Gestore dei volumi: trova le partizioni dei dischi e avvia un servizio dei file per ognuna di
//! quelle in uso.
//!
//! Ogni servizio raggiunge solo la propria partizione e un suo errore non riguarda gli altri. Il
//! gestore non legge mai i file: consegna al servizio il canale di chi ne ha bisogno.

#![no_std]
#![no_main]

extern crate alloc;

macro_rules! log {
    ($($argument:tt)*) => {
        // Il registro serve a capire che cosa è successo: un errore non deve fermare il gestore.
        let _ = nova_rt::log_format(format_args!($($argument)*));
    };
}

mod external;
mod vault;

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::arch::naked_asm;
use core::cell::RefCell;
use core::fmt;
use core::iter;
use core::time::Duration;

use nova_block_client::RemoteDisk;
use nova_disk_format::{Format, Label, Seed};
use nova_file_protocol::{Error as FileError, MAX_PATH, owner};
use nova_file_server::saved;
use nova_partition::{Partition, SECTOR, Size, Table};
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Event, Handle, Message, wait};
use nova_rt::memory::SharedMemory;
use nova_rt::process::{Launch, Limits, MANY_THREADS, Outcome, Process, Program};
use nova_rt::{CallError, MAX_WAIT, Rights};
use nova_sealed_volume::Seal;
use nova_volumes::external::Losses;
use nova_volumes::{
    ADD_CLIENT, ADD_DISK, ADD_EXTERNAL_DISK, ADD_SOURCE, CLOSE, CLOSE_CARD, CLOSED, Catalog,
    DISK_LOST, DISK_READY, END, Ended, Id, LIST, LOCK, MAX_ACTIVE, MAX_CLIENTS, MAX_DISKS,
    MAX_OPEN, MAX_SOURCES, MAX_UNLOCKED, OPEN, OPENED, OpenRequest, PROTECT, PROTOCOL, Phase,
    REFUSED, Refusal, SET_PROGRAM, UNLOCK, VOLUME,
};

use external::{Client, Source};
use vault::Vault;
use zeroize::Zeroizing;

#[global_allocator]
static HEAP: Heap = Heap::new();

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Pagine di ogni servizio, comprese quelle del suo stack. Le cache del filesystem ne occupano circa 500 e il programma
/// circa 400; le altre servono per i momenti in cui ne chiede di più. Se non bastano il servizio si ferma, e con lui ciò
/// che lo usa.
const PAGES: u64 = 3000;
const STACK_PAGES: u32 = 128;
/// Tempo concesso a ogni servizio per rendere permanenti le modifiche quando il gestore si chiude.
const STOP_TIMEOUT: Duration = Duration::from_secs(10);
/// Tempo concesso a un driver per consegnare un disco già pronto.
const TAKE_TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
}

extern "C" fn start(_: u64, _: u64, owner: u64) -> ! {
    let Some(owner) = Handle::from_raw(owner).map(Channel) else {
        panic!("canale iniziale assente");
    };
    let mut manager = Manager {
        owner,
        program: None,
        disks: [const { None }; MAX_DISKS],
        sources: [const { None }; MAX_SOURCES],
        clients: [const { None }; MAX_CLIENTS],
        catalog: Catalog::default(),
        losses: Losses::default(),
        waiting: Vec::new(),
        vaults: Vec::new(),
        closing: Vec::new(),
    };
    manager.run();
    manager.stop();
    nova_rt::exit(0)
}

/// Che cosa deve fare un servizio dei file.
#[derive(Clone, Copy)]
enum Task {
    Mount {
        can_change: bool,
        /// Impronte con cui controllare il volume.
        seal: Option<Seal>,
    },
    /// Cancellare il disco e crearvi un volume vuoto.
    Prepare(Format, Label, Seed),
    /// Creare un volume vuoto nella partizione.
    Format(Format, Label, Seed),
}

/// Byte della richiesta di creare un volume, senza il nome.
const NEW: usize = 1 + size_of::<Seed>();

/// Servizio dei file in esecuzione.
struct Service {
    process: Process,
    /// Assente dopo la richiesta di chiudere.
    owner: Option<Channel>,
    /// Può modificare il volume.
    can_change: bool,
    /// La chiusura è stata chiesta, quindi va comunicata.
    announce: bool,
    /// Ciò che permette a un altro servizio di ritrovare i suoi client.
    kept: Option<Kept>,
}

/// Memoria in cui un servizio annota i propri client, e quelli che lascia al successivo: vedere `owner::MOUNT`.
struct Kept {
    board: SharedMemory,
    clients: Option<Handle>,
}

impl Kept {
    fn new() -> Result<Self, CallError> {
        let board = SharedMemory::new(saved::length(MAX_WAIT))?;
        Ok(Self {
            board,
            clients: None,
        })
    }

    /// Handle per il servizio.
    fn share(&mut self) -> Result<[Option<Handle>; 2], CallError> {
        let rights = Rights::READ | Rights::WRITE | Rights::TRANSFER;
        Ok([Some(self.board.0.duplicate(rights)?), self.clients.take()])
    }
}

/// Un volume il cui servizio si è interrotto, con i client che attendono il prossimo.
struct Waiting {
    volume: Id,
    can_change: bool,
    kept: Kept,
}

impl Service {
    fn start(
        (program, arguments): &(Program, [u64; 2]),
        disk: Channel,
        task: Task,
        mut kept: Option<Kept>,
    ) -> Result<Self, CallError> {
        let [near, far] = Channel::pair()?;
        let launch = Launch {
            pages: PAGES,
            stack_pages: STACK_PAGES,
            arguments: *arguments,
            // Non per i thread, ma per i canali di tutti i suoi client.
            many_threads: true,
            limits: Limits {
                threads: MANY_THREADS,
                ..Limits::NONE
            },
            ..Launch::ORDINARY
        };
        let process = program.start_with(&launch, Some(far.0))?;
        let mut data = [0; NEW + Label::MAX_LENGTH];
        let (kind, length) = match task {
            Task::Mount { seal: None, .. } => (owner::MOUNT, 0),
            Task::Mount {
                seal: Some(seal), ..
            } => {
                data[..Seal::LENGTH].copy_from_slice(&seal.encode());
                (owner::MOUNT, Seal::LENGTH)
            }
            Task::Prepare(format, label, seed) | Task::Format(format, label, seed) => {
                data[0] = format as u8;
                data[1..NEW].copy_from_slice(&seed);
                let label = label.as_str().as_bytes();
                data[NEW..][..label.len()].copy_from_slice(label);
                let is_whole = matches!(task, Task::Prepare(..));
                let kind = if is_whole {
                    owner::PREPARE
                } else {
                    owner::FORMAT
                };
                (kind, NEW + label.len())
            }
        };
        let shared = kept.as_mut().map(Kept::share).transpose()?;
        let [board, clients] = shared.unwrap_or_default();
        let mut message = Message {
            protocol: owner::PROTOCOL,
            kind,
            data: &data[..length],
            handles: [Some(disk.0), board, clients, None],
        };
        near.send(&mut message, NOW)?;
        Ok(Self {
            process,
            owner: Some(near),
            can_change: matches!(
                task,
                Task::Mount {
                    can_change: true,
                    ..
                }
            ),
            announce: false,
            kept,
        })
    }

    /// Consegna un nuovo client e restituisce l'altro capo del suo canale. Non attende: se il
    /// filesystem o la cartella non vanno bene il canale si chiude.
    fn connect(&self, request: &OpenRequest<'_>) -> Result<Handle, CallError> {
        let service = self.owner.as_ref().ok_or(CallError::Closed)?;
        let [near, far] = Channel::pair()?;
        let mut data = [0; 1 + MAX_PATH];
        let length = 1 + request.path.len();
        data[0] = request.access.to_byte();
        data[1..length].copy_from_slice(request.path);
        let mut message = Message {
            protocol: owner::PROTOCOL,
            kind: owner::CLIENT,
            data: &data[..length],
            handles: [Some(far.0), None, None, None],
        };
        service.send(&mut message, NOW)?;
        Ok(near.0)
    }

    /// Client che il servizio ha lasciato al successivo prima di finire.
    fn left_clients(&self) -> Option<Handle> {
        let owner = self.owner.as_ref()?;
        loop {
            let received = owner.receive(&mut [0], NOW).ok()?;
            if (received.protocol, received.kind) == (owner::PROTOCOL, owner::CLIENTS) {
                let [clients, ..] = received.handles;
                return clients;
            }
        }
    }

    /// Esito, se il servizio è finito.
    fn outcome(&self) -> Option<Ended> {
        let outcome = self.process.outcome().ok()??;
        match outcome {
            Outcome::Exited(0) => return Some(Ended::Cleanly),
            Outcome::Exited(owner::LOST_CHANGES) => return Some(Ended::ChangesLost),
            Outcome::Exited(_) => {}
            // Non si sa a che punto fosse.
            _ if self.can_change => return Some(Ended::ChangesLost),
            _ => {}
        }
        let mut data = [0];
        // La risposta resta in coda anche dopo la fine di chi l'ha inviata.
        let answer = self
            .owner
            .as_ref()
            .map(|owner| owner.receive(&mut data, NOW));
        Some(match answer {
            Some(Ok(received))
                if (received.protocol, received.kind) == (owner::PROTOCOL, owner::FAILED) =>
            {
                let error = FileError::from_byte(data[0]);
                log!("Filesystem rifiutato: {error:?}");
                Ended::NotMounted
            }
            _ => Ended::Interrupted,
        })
    }
}

struct Slot {
    disk: RemoteDisk,
    /// Scheda che lo contiene, zero se non si può togliere.
    card: u32,
    /// Collegato a computer acceso: lo vedono anche i client, e si modifica solo se uno di loro lo chiede.
    is_external: bool,
    /// Collegamento a cui si riferisce la descrizione mostrata ai client.
    connection: u32,
    is_readable: bool,
    /// Intanto i suoi volumi risultano assenti.
    preparation: Option<Preparation>,
    repair: Option<Repair>,
}

/// Un volume affidato a chi lo ripara, che lo legge e lo scrive senza passare da un filesystem.
struct Repair {
    volume: Id,
    /// L'altra parte lo chiude alla fine.
    end: Channel,
}

/// Un disco che si sta cancellando, o su cui si sta creando un volume.
struct Preparation {
    service: Service,
    /// Tabella letta all'inizio e partizione da aggiungere, quando il suo volume è pronto.
    addition: Option<(Box<Table>, Partition)>,
}

impl Slot {
    fn new(disk: RemoteDisk, is_external: bool, card: u32) -> Self {
        Self {
            disk,
            card,
            is_external,
            connection: 0,
            is_readable: true,
            preparation: None,
            repair: None,
        }
    }

    /// Canale limitato a una partizione.
    fn share(&self, partition: Partition, can_change: bool) -> Result<Channel, Refusal> {
        let (first, sectors) = (partition.first, partition.sectors);
        let channel = if can_change {
            self.disk.share(first, sectors)
        } else {
            self.disk.share_read_only(first, sectors)
        };
        channel.map_err(|_| Refusal::Busy)
    }

    fn is_encrypted(&mut self, partition: Partition) -> Result<bool, Refusal> {
        let mut sector = [0; SECTOR];
        let result = self.disk.read(partition.first, &mut sector);
        result.map_err(|_| Refusal::Busy)?;
        Ok(nova_encrypted_volume::is_first_sector(&sector))
    }
}

struct Manager {
    /// Verso chi ha avviato il gestore.
    owner: Channel,
    /// Servizio dei file e i suoi argomenti.
    program: Option<(Program, [u64; 2])>,
    disks: [Option<Slot>; MAX_DISKS],
    sources: [Option<Source>; MAX_SOURCES],
    clients: [Option<Client>; MAX_CLIENTS],
    catalog: Catalog<Service>,
    losses: Losses,
    waiting: Vec<Waiting>,
    /// Volumi cifrati aperti, o la cui frase si sta provando.
    vaults: Vec<Vault>,
    /// Schede che si stanno fermando.
    closing: Vec<ClosingCard>,
}

/// Scheda i cui dischi non si aprono più.
struct ClosingCard {
    number: u32,
    /// Chi l'ha chiesto sa che nessuno li usa più.
    is_reported: bool,
}

/// Prime cifre di un identificatore, che bastano a riconoscerlo nel registro.
struct Short<'a>(&'a Id);

impl fmt::Display for Short<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Nella forma testuale il primo gruppo è scritto al contrario.
        let mut bytes = self.0[..4].iter().rev();
        bytes.try_for_each(|byte| write!(formatter, "{byte:02x}"))
    }
}

impl Manager {
    /// Lavora finché chi ha avviato il gestore non chiude il canale.
    fn run(&mut self) {
        loop {
            let has_new_disks = self.wait();
            self.check_sources();
            if self.check_disks() || has_new_disks {
                self.collect();
            }
            self.check_services();
            self.check_vaults();
            self.resume();
            self.answer_clients();
            if !self.answer() {
                return;
            }
        }
    }

    /// Vero se un driver ha segnalato dischi nuovi.
    fn wait(&self) -> bool {
        const MAX: usize =
            1 + 2 * MAX_SOURCES + 2 * MAX_DISKS + MAX_ACTIVE + MAX_CLIENTS + MAX_UNLOCKED;
        let mut handles = [&self.owner.0; MAX];
        let mut count = 1;
        let sources = || self.sources.iter().flatten();
        let events = sources().map(|source| &source.event.0);
        let first_other = 1 + sources().count();
        let channels = sources().map(|source| &source.channel.0);
        let clients = self.clients.iter().flatten();
        let channels = channels.chain(clients.map(|client| &client.channel.0));
        let disks = self.disks.iter().flatten();
        let disks = disks.flat_map(|slot| {
            let repair = slot.repair.as_ref().map(|repair| &repair.end.0);
            iter::once(&slot.disk.channel().0).chain(repair)
        });
        let services = self.catalog.entries().iter().filter_map(|entry| {
            let Phase::Active { service, .. } = &entry.phase else {
                return None;
            };
            Some(&service.process.0)
        });
        let preparations = self.preparations().map(|service| &service.process.0);
        let vaults = self.vaults.iter().map(|vault| &vault.owner.0);
        let services = services.chain(preparations).chain(vaults);
        for handle in events.chain(channels).chain(disks).chain(services) {
            handles[count] = handle;
            count += 1;
        }
        let timeout = self
            .next_resume()
            .map(|at| at.saturating_sub(nova_rt::now()));
        match wait(&handles[..count], timeout) {
            Ok(ready) => (1..first_other).contains(&ready),
            Err(CallError::TimedOut) => false,
            Err(_) => {
                // Risorsa esaurita per un momento: si riprova tra poco.
                nova_rt::yield_now();
                false
            }
        }
    }

    fn send(&self, kind: u32, data: &[u8], handle: Option<Handle>) {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            handles: [handle, None, None, None],
        };
        // Se la coda è piena chi ha avviato il gestore non legge le risposte: perde questa.
        let _ = self.owner.send(&mut message, NOW);
    }

    fn refuse(&self, reason: Refusal) {
        self.send(REFUSED, &[reason as u8], None);
    }

    /// Tra una richiesta e l'altra il driver non invia nulla: il canale dice solo se c'è ancora.
    /// Vero se ne manca qualcuno.
    fn check_disks(&mut self) -> bool {
        let mut has_lost = false;
        for index in 0..MAX_DISKS {
            let is_lost = self.disks[index].as_ref().is_some_and(|slot| {
                slot.disk.channel().receive(&mut [], NOW).err() != Some(CallError::TimedOut)
            });
            if is_lost {
                log!("Disco {index} assente");
                self.disks[index] = None;
                self.release(index as u32);
                self.send(DISK_LOST, &(index as u32).to_le_bytes(), None);
                has_lost = true;
            }
        }
        if has_lost {
            self.announce();
        }
        has_lost
    }

    /// Ferma i servizi di un disco che non c'è più.
    fn release(&mut self, disk: u32) {
        self.catalog.remove_disk(disk);
        for entry in self.catalog.entries_mut() {
            if let Phase::Active {
                service, closing, ..
            } = &mut entry.phase
                && entry.disk == disk
            {
                *closing = true;
                service.owner = None;
            }
        }
    }

    /// Quando riparte il primo dei servizi interrotti.
    fn next_resume(&self) -> Option<Duration> {
        let volumes = self.catalog.entries().iter().filter(|entry| {
            let mut waiting = self.waiting.iter();
            waiting.any(|waiting| waiting.volume == entry.partition.id.0)
        });
        let pauses = volumes.map(|entry| match entry.phase {
            Phase::Paused(until) => until,
            _ => Duration::ZERO,
        });
        pauses.min()
    }

    /// Fa ripartire i servizi interrotti con client in attesa.
    fn resume(&mut self) {
        let now = nova_rt::now();
        for index in (0..self.waiting.len()).rev() {
            let Waiting {
                volume, can_change, ..
            } = self.waiting[index];
            let entry = self.catalog.find(&volume);
            if entry.is_some_and(|entry| matches!(entry.phase, Phase::Paused(until) if now < until))
            {
                continue;
            }
            // Se non riesce non si riprova: i canali si chiudono, e chi ne chiede altri riceve il motivo.
            if let Err(reason) = self.start_service(&volume, can_change) {
                log!("Volume {}: client perduti, {reason:?}", Short(&volume));
                self.waiting.retain(|waiting| waiting.volume != volume);
            }
        }
    }

    fn check_services(&mut self) {
        let now = nova_rt::now();
        let mut has_ended = false;
        for index in 0..self.catalog.entries().len() {
            let entry = &mut self.catalog.entries_mut()[index];
            let Phase::Active { service, .. } = &entry.phase else {
                continue;
            };
            let Some(how) = service.outcome() else {
                continue;
            };
            let id = entry.partition.id.0;
            let Some((mut service, closing)) = entry.end(how, now) else {
                continue;
            };
            has_ended = true;
            if how == Ended::ChangesLost {
                self.losses.count += 1;
                self.losses.volume = id;
                log!("Volume {}: modifiche perse", Short(&id));
            }
            let state = entry.describe().state;
            // Se non può ripartire i canali dei client si chiudono.
            if matches!(entry.phase, Phase::Paused(_))
                && let Some(mut kept) = service.kept.take()
            {
                kept.clients = service.left_clients();
                self.waiting.push(Waiting {
                    volume: id,
                    can_change: service.can_change,
                    kept,
                });
            }
            if !closing {
                log!("Volume {}: servizio finito, {how:?}, {state:?}", Short(&id));
            }
            if service.announce {
                let mut data = [0; 17];
                data[..16].copy_from_slice(&id);
                data[16] = (how != Ended::Cleanly).into();
                self.send(CLOSED, &data, None);
            }
        }
        if has_ended | self.check_preparations() | self.check_repairs() {
            self.announce();
        }
        self.check_cards();
    }

    /// Esegue al massimo una richiesta. Falso se il canale è chiuso.
    fn answer(&mut self) -> bool {
        // Può contenere la frase di un volume.
        let mut buffer = Zeroizing::new([0; MAX_OPEN]);
        let received = match self.owner.receive(&mut buffer[..], NOW) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return true,
            Err(_) => return false,
        };
        let data = &buffer[..received.length];
        let mut handles = received.handles;
        if (received.protocol, received.kind) == (PROTOCOL, ADD_SOURCE) {
            let result = match handles {
                [Some(channel), Some(event), None, None] => card(data)
                    .and_then(|card| self.add_source(Channel(channel), Event(event), card)),
                _ => Err(Refusal::Request),
            };
            if let Err(reason) = result {
                self.refuse(reason);
            }
            return true;
        }
        let handle = handles[0].take();
        let result = match (received.protocol, received.kind, handle) {
            (PROTOCOL, ADD_CLIENT, Some(client)) => self.add_client(Channel(client), true),
            (PROTOCOL, SET_PROGRAM, Some(program)) => self.set_program(Program(program), data),
            (PROTOCOL, ADD_DISK, Some(disk)) => self.add_disk(Channel(disk), data),
            (PROTOCOL, ADD_EXTERNAL_DISK, Some(disk)) => {
                card(data).and_then(|card| self.add_single(Channel(disk), card))
            }
            (PROTOCOL, CLOSE_CARD, None) => number(data).map(|card| self.close_card(card)),
            (PROTOCOL, LIST, None) => self.describe(data),
            (PROTOCOL, OPEN, None) => self.open(data),
            (PROTOCOL, CLOSE, None) => self.close(data, true),
            (PROTOCOL, PROTECT, None) => self.protect(data),
            (PROTOCOL, UNLOCK, None) => self.unlock(data),
            (PROTOCOL, LOCK, None) => self.lock(data),
            _ => Err(Refusal::Request),
        };
        if let Err(reason) = result {
            self.refuse(reason);
        }
        true
    }

    fn set_program(&mut self, program: Program, data: &[u8]) -> Result<(), Refusal> {
        let ([first, second], []) = data.as_chunks::<8>() else {
            return Err(Refusal::Request);
        };
        let arguments = [first, second].map(|bytes| u64::from_le_bytes(*bytes));
        self.program = Some((program, arguments));
        Ok(())
    }

    fn add_disk(&mut self, channel: Channel, data: &[u8]) -> Result<(), Refusal> {
        let number = number(data)?;
        let slot = self.disks.get(number as usize).ok_or(Refusal::Request)?;
        if slot.is_some() {
            return Err(Refusal::Busy);
        }
        let mut disk = RemoteDisk::new(channel).map_err(|_| Refusal::Missing)?;
        let table = read_table(&mut disk, false)?;
        let count = self.add_partitions(number, &table);
        self.disks[number as usize] = Some(Slot::new(disk, false, 0));
        self.return_disk(number);
        self.tell_ready(number, count);
        Ok(())
    }

    /// Aggiorna i volumi di un disco e restituisce quanti sono.
    fn add_partitions(&mut self, number: u32, table: &Table) -> usize {
        let disk = number;
        let partitions = (0..).zip(&table.partitions);
        let partitions = partitions.filter_map(|(number, partition)| Some((number, (*partition)?)));
        let count = self.catalog.add_disk(disk, partitions);
        log!("Disco {disk}: {count} partizioni");
        if table.from_backup {
            log!("Disco {disk}: la prima tabella delle partizioni è danneggiata, usata la copia");
        }
        count
    }

    fn tell_ready(&self, number: u32, count: usize) {
        let mut data = [0; 8];
        data[..4].copy_from_slice(&number.to_le_bytes());
        data[4..].copy_from_slice(&(count as u32).to_le_bytes());
        self.send(DISK_READY, &data, None);
    }

    fn describe(&self, data: &[u8]) -> Result<(), Refusal> {
        match self.catalog.entries().get(number(data)? as usize) {
            Some(entry) => self.send(VOLUME, &entry.describe().encode(), None),
            None => self.send(END, &[], None),
        }
        Ok(())
    }

    fn open(&mut self, data: &[u8]) -> Result<(), Refusal> {
        let request = OpenRequest::decode(data).ok_or(Refusal::Request)?;
        let folder = self.open_folder(&request, false)?;
        self.send(OPENED, &[], Some(folder));
        Ok(())
    }

    /// Canale verso una cartella, dopo aver avviato il servizio del volume se serve. `can_change` permette di
    /// modificare un disco esterno.
    fn open_folder(
        &mut self,
        request: &OpenRequest<'_>,
        can_change: bool,
    ) -> Result<Handle, Refusal> {
        self.start_service(&request.id, can_change)?;
        let entry = self.catalog.find(&request.id).ok_or(Refusal::Missing)?;
        let service = entry.usable(nova_rt::now())?.ok_or(Refusal::Busy)?;
        service.connect(request).map_err(|_| Refusal::Busy)
    }

    /// Avvia il servizio di un volume, se non è già in uso. Se il precedente si è interrotto ne ritrova i client.
    fn start_service(&mut self, id: &Id, can_change: bool) -> Result<(), Refusal> {
        if self.is_repairing(id) {
            return Err(Refusal::Busy);
        }
        let active = self.active();
        let entry = self.catalog.find(id).ok_or(Refusal::Missing)?;
        let now = nova_rt::now();
        if entry.usable(now)?.is_none() {
            if active == MAX_ACTIVE {
                return Err(Refusal::Limit);
            }
            let program = self.program.as_ref().ok_or(Refusal::Request)?;
            let slot = self.disks[entry.disk as usize]
                .as_mut()
                .ok_or(Refusal::Missing)?;
            let can_change = !entry.is_protected && (!slot.is_external || can_change);
            let mut vaults = self.vaults.iter();
            let partition = match vaults.find(|vault| vault.volume == *id && vault.is_open) {
                Some(vault) => vault.connect().map_err(|_| Refusal::Busy)?,
                None if slot.is_encrypted(entry.partition)? => return Err(Refusal::Locked),
                None => slot.share(entry.partition, can_change)?,
            };
            let seal = entry.seal;
            let mut waiting = self.waiting.iter();
            let kept = match waiting.position(|waiting| waiting.volume == *id) {
                Some(place) => Some(self.waiting.swap_remove(place).kept),
                // Un disco esterno può sparire in ogni momento: chi lo usa se lo aspetta.
                None if slot.is_external => None,
                None => Some(Kept::new().map_err(|_| Refusal::Limit)?),
            };
            let task = Task::Mount { can_change, seal };
            let service = Service::start(program, partition, task, kept);
            entry.start(service.map_err(|_| Refusal::Limit)?, now);
        }
        Ok(())
    }

    /// Servizi in esecuzione.
    fn active(&self) -> usize {
        let volumes = self.catalog.entries().iter();
        let volumes = volumes.filter(|entry| matches!(entry.phase, Phase::Active { .. }));
        volumes.count() + self.preparations().count()
    }

    fn protect(&mut self, data: &[u8]) -> Result<(), Refusal> {
        let (id, seal) = data
            .split_first_chunk::<{ size_of::<Id>() }>()
            .ok_or(Refusal::Request)?;
        let seal = match seal {
            [] => None,
            seal => Some(Seal::decode(seal).ok_or(Refusal::Request)?),
        };
        let entry = self.catalog.find(id).ok_or(Refusal::Missing)?;
        if entry.is_in_use() || self.vaults.iter().any(|vault| vault.volume == *id) {
            return Err(Refusal::Busy);
        }
        entry.is_protected = true;
        entry.seal = seal;
        Ok(())
    }

    /// `announce` indica se avvisare chi ha avviato il gestore quando il servizio ha finito.
    fn close(&mut self, data: &[u8], announce: bool) -> Result<(), Refusal> {
        let id: &Id = data.try_into().map_err(|_| Refusal::Request)?;
        let entry = self.catalog.find(id).ok_or(Refusal::Missing)?;
        let Phase::Active {
            service, closing, ..
        } = &mut entry.phase
        else {
            return Err(Refusal::Missing);
        };
        *closing = true;
        service.owner = None;
        service.announce = announce;
        Ok(())
    }

    /// Conclude il lavoro di tutti i servizi, insieme.
    fn stop(&mut self) {
        let mut services = [const { None }; MAX_ACTIVE];
        let entries = self.catalog.entries_mut().iter_mut();
        let active = entries.filter_map(|entry| match &mut entry.phase {
            Phase::Active { service, .. } => Some(service),
            _ => None,
        });
        let slots = self.disks.iter_mut().flatten();
        let preparations = slots.filter_map(|slot| slot.preparation.as_mut());
        let preparations = preparations.map(|preparation| &mut preparation.service);
        for (slot, service) in services.iter_mut().zip(active.chain(preparations)) {
            service.owner = None;
            *slot = Some(&service.process);
        }
        let end = nova_rt::now() + STOP_TIMEOUT;
        for process in services.into_iter().flatten() {
            let left = end.saturating_sub(nova_rt::now());
            if wait(&[&process.0], Some(left)).is_err() {
                log!("Un servizio dei file non ha finito in tempo");
                let _ = process.stop();
            }
        }
        for vault in self.vaults.drain(..) {
            vault.stop(end.saturating_sub(nova_rt::now()));
        }
    }
}

/// Cambia la tabella di un disco esterno, che deve essere ancora `expected`.
fn change_table(
    disk: &mut RemoteDisk,
    expected: &Table,
    removed: &[usize],
    added: &[Partition],
) -> Result<(), Refusal> {
    let size = table_size(disk);
    let disk = RefCell::new(disk);
    let result = nova_partition::change(
        size,
        expected,
        removed,
        added,
        |sector, data| disk.borrow_mut().read(sector, data),
        |sector, data| disk.borrow_mut().write(sector, data),
    );
    // Una scrittura non riuscita lascia comunque valida una delle due copie.
    let flushed = disk.borrow_mut().flush();
    table_result(result, flushed)
}

/// Cambia la lunghezza di una partizione, con le stesse regole di [`change_table`].
fn resize_partition(
    disk: &mut RemoteDisk,
    expected: &Table,
    place: usize,
    sectors: u64,
) -> Result<(), Refusal> {
    let size = table_size(disk);
    let disk = RefCell::new(disk);
    let result = nova_partition::resize(
        size,
        expected,
        place,
        sectors,
        |sector, data| disk.borrow_mut().read(sector, data),
        |sector, data| disk.borrow_mut().write(sector, data),
    );
    let flushed = disk.borrow_mut().flush();
    table_result(result, flushed)
}

fn table_result<E, F>(
    result: Result<(), nova_partition::Error<E>>,
    flushed: Result<(), F>,
) -> Result<(), Refusal> {
    match result {
        Ok(()) => flushed.map_err(|_| Refusal::Missing),
        Err(nova_partition::Error::Disk(_) | nova_partition::Error::Changed) => {
            Err(Refusal::Missing)
        }
        Err(_) => Err(Refusal::Table),
    }
}

/// Numero della scheda che accompagna un disco, zero se manca.
fn card(data: &[u8]) -> Result<u32, Refusal> {
    if data.is_empty() {
        return Ok(0);
    }
    number(data)
}

fn number(data: &[u8]) -> Result<u32, Refusal> {
    let data = data.try_into().map_err(|_| Refusal::Request)?;
    Ok(u32::from_le_bytes(data))
}

fn table_size(disk: &RemoteDisk) -> Size {
    let description = disk.description();
    Size {
        sectors: description.sectors,
        block: description.block,
    }
}

/// Nello heap, perché occupa diversi KiB.
fn read_table(disk: &mut RemoteDisk, is_external: bool) -> Result<Box<Table>, Refusal> {
    let size = table_size(disk);
    let read = |sector, data: &mut [u8; SECTOR]| disk.read(sector, data);
    let table = if is_external {
        nova_partition::read_external(size, read)
    } else {
        nova_partition::read(size, read)
    };
    match table {
        Ok(table) => Ok(Box::new(table)),
        Err(nova_partition::Error::Disk(_)) => Err(Refusal::Missing),
        Err(_) => Err(Refusal::Table),
    }
}

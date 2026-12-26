//! Gestore dei volumi: trova le partizioni dei dischi e avvia un servizio dei file per ognuna di
//! quelle in uso.
//!
//! Ogni servizio raggiunge solo la propria partizione e un suo errore non riguarda gli altri. Il
//! gestore non legge mai i file: consegna al servizio il canale di chi ne ha bisogno.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::boxed::Box;
use core::arch::naked_asm;
use core::fmt;
use core::time::Duration;

use nova_block_client::RemoteDisk;
use nova_file_protocol::{Error as FileError, MAX_PATH, owner};
use nova_partition::Table;
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::process::{Launch, Outcome, Process, Program};
use nova_rt::{CallError, log_format};
use nova_volumes::{
    ADD_DISK, CLOSE, CLOSED, Catalog, DISK_LOST, DISK_READY, END, Ended, Id, LIST, MAX_ACTIVE,
    MAX_DISKS, MAX_OPEN, OPEN, OPENED, OpenRequest, PROTECT, PROTOCOL, Phase, REFUSED, Refusal,
    SET_PROGRAM, VOLUME,
};

#[global_allocator]
static HEAP: Heap = Heap::new();

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Pagine di ogni servizio e del suo stack.
const PAGES: u64 = 1500;
const STACK_PAGES: u32 = 128;
/// Tempo concesso a ogni servizio per rendere permanenti le modifiche quando il gestore si chiude.
const STOP_TIMEOUT: Duration = Duration::from_secs(10);

macro_rules! log {
    ($($argument:tt)*) => {
        // Il registro serve a capire che cosa è successo: un errore non deve fermare il gestore.
        let _ = log_format(format_args!($($argument)*));
    };
}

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
        catalog: Catalog::default(),
    };
    manager.run();
    manager.stop();
    nova_rt::exit(0)
}

/// Servizio dei file in esecuzione.
struct Service {
    process: Process,
    /// Assente dopo la richiesta di chiudere.
    owner: Option<Channel>,
    /// La chiusura è stata chiesta, quindi va comunicata.
    announce: bool,
}

impl Service {
    fn start(
        (program, arguments): &(Program, [u64; 2]),
        partition: Channel,
    ) -> Result<Self, CallError> {
        let [near, far] = Channel::pair()?;
        let launch = Launch {
            pages: PAGES,
            stack_pages: STACK_PAGES,
            arguments: *arguments,
            ..Launch::ORDINARY
        };
        let process = program.start_with(&launch, Some(far.0))?;
        let mut mount = Message {
            protocol: owner::PROTOCOL,
            kind: owner::MOUNT,
            handles: [Some(partition.0), None, None, None],
            ..Message::default()
        };
        near.send(&mut mount, NOW)?;
        Ok(Self {
            process,
            owner: Some(near),
            announce: false,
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

    /// Esito, se il servizio è finito.
    fn outcome(&self) -> Option<Ended> {
        let outcome = self.process.outcome().ok()??;
        if outcome == Outcome::Exited(0) {
            return Some(Ended::Cleanly);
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

struct Manager {
    /// Verso chi ha avviato il gestore.
    owner: Channel,
    /// Servizio dei file e i suoi argomenti.
    program: Option<(Program, [u64; 2])>,
    disks: [Option<RemoteDisk>; MAX_DISKS],
    catalog: Catalog<Service>,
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
            self.wait();
            self.check_disks();
            self.check_services();
            if !self.answer() {
                return;
            }
        }
    }

    fn wait(&self) {
        let mut handles = [&self.owner.0; 1 + MAX_DISKS + MAX_ACTIVE];
        let mut count = 1;
        let disks = self.disks.iter().flatten().map(|disk| &disk.channel().0);
        let services = self.catalog.entries().iter().filter_map(|entry| {
            let Phase::Active { service, .. } = &entry.phase else {
                return None;
            };
            Some(&service.process.0)
        });
        for handle in disks.chain(services) {
            handles[count] = handle;
            count += 1;
        }
        if wait(&handles[..count], None).is_err() {
            // Risorsa esaurita per un momento: si riprova tra poco.
            nova_rt::yield_now();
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
    fn check_disks(&mut self) {
        for index in 0..MAX_DISKS {
            let is_lost = self.disks[index].as_ref().is_some_and(|disk| {
                disk.channel().receive(&mut [], NOW).err() != Some(CallError::TimedOut)
            });
            if is_lost {
                log!("Disco {index} assente");
                self.disks[index] = None;
                self.release(index as u32);
                self.send(DISK_LOST, &(index as u32).to_le_bytes(), None);
            }
        }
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

    fn check_services(&mut self) {
        let now = nova_rt::now();
        for index in 0..self.catalog.entries().len() {
            let entry = &mut self.catalog.entries_mut()[index];
            let Phase::Active { service, .. } = &entry.phase else {
                continue;
            };
            let Some(how) = service.outcome() else {
                continue;
            };
            let id = entry.partition.id.0;
            let Some((service, closing)) = entry.end(how, now) else {
                continue;
            };
            let state = entry.describe().state;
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
    }

    /// Esegue al massimo una richiesta. Falso se il canale è chiuso.
    fn answer(&mut self) -> bool {
        let mut buffer = [0; MAX_OPEN];
        let received = match self.owner.receive(&mut buffer, NOW) {
            Ok(received) => received,
            Err(CallError::TimedOut) => return true,
            Err(_) => return false,
        };
        let data = &buffer[..received.length];
        let [handle, ..] = received.handles;
        let result = match (received.protocol, received.kind, handle) {
            (PROTOCOL, SET_PROGRAM, Some(program)) => self.set_program(Program(program), data),
            (PROTOCOL, ADD_DISK, Some(disk)) => self.add_disk(Channel(disk), data),
            (PROTOCOL, LIST, None) => self.describe(data),
            (PROTOCOL, OPEN, None) => self.open(data),
            (PROTOCOL, CLOSE, None) => self.close(data),
            (PROTOCOL, PROTECT, None) => self.protect(data),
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
        let table = read_table(&mut disk)?;
        let partitions = (0..).zip(&table.partitions);
        let partitions = partitions.filter_map(|(number, partition)| Some((number, (*partition)?)));
        let count = self.catalog.add_disk(number, partitions);
        self.disks[number as usize] = Some(disk);
        log!("Disco {number}: {count} partizioni");
        if table.from_backup {
            log!("Disco {number}: la prima tabella delle partizioni è danneggiata, usata la copia");
        }
        let mut data = [0; 8];
        data[..4].copy_from_slice(&number.to_le_bytes());
        data[4..].copy_from_slice(&(count as u32).to_le_bytes());
        self.send(DISK_READY, &data, None);
        Ok(())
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
        let active = self.catalog.entries().iter();
        let active = active
            .filter(|entry| matches!(entry.phase, Phase::Active { .. }))
            .count();
        let entry = self.catalog.find(&request.id).ok_or(Refusal::Missing)?;
        let now = nova_rt::now();
        if entry.usable(now)?.is_none() {
            if active == MAX_ACTIVE {
                return Err(Refusal::Limit);
            }
            let program = self.program.as_ref().ok_or(Refusal::Request)?;
            let disk = self.disks[entry.disk as usize]
                .as_ref()
                .ok_or(Refusal::Missing)?;
            let (first, sectors) = (entry.partition.first, entry.partition.sectors);
            let partition = if entry.is_protected {
                disk.share_read_only(first, sectors)
            } else {
                disk.share(first, sectors)
            };
            let partition = partition.map_err(|_| Refusal::Busy)?;
            let service = Service::start(program, partition).map_err(|_| Refusal::Limit)?;
            entry.start(service, now);
        }
        let service = entry.usable(now)?.ok_or(Refusal::Busy)?;
        let client = service.connect(&request).map_err(|_| Refusal::Busy)?;
        self.send(OPENED, &[], Some(client));
        Ok(())
    }

    fn protect(&mut self, data: &[u8]) -> Result<(), Refusal> {
        let id: &Id = data.try_into().map_err(|_| Refusal::Request)?;
        let entry = self.catalog.find(id).ok_or(Refusal::Missing)?;
        if matches!(entry.phase, Phase::Active { .. }) {
            return Err(Refusal::Busy);
        }
        entry.is_protected = true;
        Ok(())
    }

    fn close(&mut self, data: &[u8]) -> Result<(), Refusal> {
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
        service.announce = true;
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
        for (slot, service) in services.iter_mut().zip(active) {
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
    }
}

fn number(data: &[u8]) -> Result<u32, Refusal> {
    let data = data.try_into().map_err(|_| Refusal::Request)?;
    Ok(u32::from_le_bytes(data))
}

/// Nello heap, perché occupa diversi KiB.
fn read_table(disk: &mut RemoteDisk) -> Result<Box<Table>, Refusal> {
    let sectors = disk.description().sectors;
    match nova_partition::read(sectors, |sector, data| disk.read(sector, data)) {
        Ok(table) => Ok(Box::new(table)),
        Err(nova_partition::Error::Disk(_)) => Err(Refusal::Missing),
        Err(_) => Err(Refusal::Table),
    }
}

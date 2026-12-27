//! Programma iniziale dell'ambiente da cui si installa e si ripara NOVA OS.
//!
//! Sostituisce `nova-system` quando il computer parte dal supporto di installazione, e non usa nulla di ciò
//! che si trova sugli altri dischi. Avvia i driver e consegna i dischi all'assistente, che decide con
//! l'utente che cosa fare. Il supporto resta in sola lettura e non compare tra i dischi da modificare.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::boxed::Box;
use core::arch::naked_asm;
use core::time::Duration;

use nova_block_client::RemoteDisk;
use nova_disk_driver::MANIFEST as DISK_DRIVER;
use nova_install_medium::MEDIUM_PARTITION;
use nova_partition::{Partition, Table};
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::process::{Outcome, Priority};
use nova_sata_driver::MANIFEST as SATA_DRIVER;
use nova_startup::{
    Child, DEVICE_PAGES, Error, MAX_NEWS, Resources, abandoned_name, add_driver, connect_all,
    identity, start_devices, take_disks,
};
use nova_supervision::{rescue, system};

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Pagine che restano a questo programma.
const OWN_PAGES: u64 = 1000;
const STACK_PAGES: u32 = 128;
/// Tempo concesso al driver di ogni disco, che può dover ripartire.
const DISK_TIMEOUT: Duration = Duration::from_secs(30);
/// L'assistente può avere una scrittura in corso.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(30);

macro_rules! log {
    ($($argument:tt)*) => {
        // Il registro serve a capire che cosa è successo: un errore non deve fermare il programma.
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
    let Some(kernel) = Handle::from_raw(channel).map(Channel) else {
        panic!("canale iniziale assente");
    };
    let result = Resources::receive(&kernel).and_then(|resources| run(&resources));
    // Un errore non fa ricominciare da solo: un'operazione sui dischi la decide l'utente.
    let code = match result {
        Ok(Outcome::Exited(0)) => {
            log!("Ambiente di recupero chiuso");
            0
        }
        Ok(Outcome::Exited(rescue::RESTART_CODE)) => system::RESTART_CODE,
        Ok(outcome) => {
            log!("Assistente interrotto: {outcome:?}");
            1
        }
        Err(error) => {
            log!("Ambiente di recupero interrotto: {error:?}");
            1
        }
    };
    nova_rt::exit(code)
}

fn run(resources: &Resources) -> Result<Outcome, Error> {
    log!("Ambiente di recupero avviato");
    let devices = start_devices(resources)?;
    add_driver(&devices, resources, "driver-disco", &DISK_DRIVER)?;
    let mut count = 0;
    let mut controllers = 0;
    for device in &resources.devices {
        let identity = identity(device)?;
        count += u8::from(DISK_DRIVER.suitability(identity).is_some());
        controllers += u8::from(SATA_DRIVER.suitability(identity).is_some());
    }
    if controllers > 0 {
        add_driver(&devices, resources, "driver-sata", &SATA_DRIVER)?;
    }

    let pages = resources.pages.saturating_sub(OWN_PAGES + DEVICE_PAGES);
    let assistant = Child::start(
        rescue::MODULE,
        resources.program(rescue::MODULE)?,
        (pages, STACK_PAGES),
        Priority::Inherited,
        rescue::PROTOCOL,
        CLOSE_TIMEOUT,
    )?;
    let mut has_medium = false;
    let abandoned = |_: &[u8]| {
        log!("Un disco non risponde");
        Ok::<_, Error>(())
    };
    let mut disks = connect_all(&devices, &DISK_DRIVER, count, DISK_TIMEOUT, abandoned)?;
    let drivers = connect_all(&devices, &SATA_DRIVER, controllers, DISK_TIMEOUT, abandoned)?;
    disks.extend(take_disks(&drivers));
    for disk in disks {
        match recognize(disk, has_medium) {
            Some(Found::Medium(medium)) => {
                has_medium = true;
                assistant.send(rescue::MEDIUM, &[], Some(medium.0))?;
            }
            Some(Found::Disk(disk)) => assistant.send(rescue::DISK, &[], Some(disk.0))?,
            None => {
                log!("Un disco non è leggibile");
            }
        }
    }
    assistant.send(rescue::START, &[], None)?;
    attend(&devices, &assistant)
}

enum Found {
    /// Partizione del supporto, in sola lettura.
    Medium(Channel),
    Disk(Channel),
}

fn recognize(channel: Channel, has_medium: bool) -> Option<Found> {
    let mut disk = RemoteDisk::new(channel).ok()?;
    let sectors = disk.description().sectors;
    // Nello heap, perché occupa diversi KiB. Un disco senza una tabella valida si può comunque installare.
    let table = nova_partition::read(sectors, |sector, data| disk.read(sector, data));
    let table: Option<Box<Table>> = table.ok().map(Box::new);
    let is_medium = |partition: &&Partition| partition.kind == MEDIUM_PARTITION;
    let medium = table.as_ref().and_then(|table| {
        let mut partitions = table.partitions.iter().flatten();
        partitions.find(is_medium).copied()
    });
    let Some(medium) = medium else {
        return disk.share(0, sectors).ok().map(Found::Disk);
    };
    if has_medium {
        // Un secondo supporto non si usa, ma non va nemmeno cancellato per errore.
        return None;
    }
    let shared = disk.share_read_only(medium.first, medium.sectors);
    shared.ok().map(Found::Medium)
}

/// Attende l'assistente, controllando anche il gestore dei dispositivi.
fn attend(devices: &Child, assistant: &Child) -> Result<Outcome, Error> {
    loop {
        if let Some(outcome) = assistant.outcome()? {
            return Ok(outcome);
        }
        let mut data = [0; MAX_NEWS];
        while let Some(received) = devices.news(&mut data)? {
            abandoned_name(&received, &data)?.ok_or(Error::Reply)?;
            // L'assistente se ne accorge dal canale di quel disco.
            log!("Un disco non risponde più");
        }
        let [process, _] = assistant.handles();
        let [manager, news] = devices.handles();
        wait(&[process, manager, news], None)?;
    }
}

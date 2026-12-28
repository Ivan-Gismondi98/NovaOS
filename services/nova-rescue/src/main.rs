//! Programma iniziale dell'ambiente da cui si installa e si ripara NOVA OS.
//!
//! Sostituisce `nova-system` quando il computer parte dal supporto di installazione, e non usa nulla di ciò
//! che si trova sugli altri dischi. Avvia i driver e consegna i dischi all'assistente, che decide con
//! l'utente che cosa fare. Il supporto resta in sola lettura e non compare tra i dischi da modificare, e nemmeno
//! gli altri dischi USB. Quelli l'assistente li riceve solo se li chiede, per copiarci i documenti.
//!
//! Se il supporto contiene il servizio grafico, l'assistente ha uno schermo, una tastiera e un mouse, vedere
//! [`graphics`], e il lettore dello schermo se c'è anche una voce, vedere [`speech`]. Altrimenti è un programma senza schermo, che serve alle prove.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::arch::naked_asm;
use core::time::Duration;

use nova_block_client::RemoteDisk;
use nova_disk_driver::MANIFEST as DISK_DRIVER;
use nova_install_medium::MEDIUM_PARTITION;
use nova_partition::{Partition, Table};
use nova_rt::CallError;
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::process::{Outcome, Priority};
use nova_sata_driver::MANIFEST as SATA_DRIVER;
use nova_startup::{
    Child, DEVICE_PAGES, Error, MAX_NEWS, News, Owned, Resources, add_driver, connect_all,
    identity, read_news, start_devices, take_disks,
};
use nova_supervision::{rescue, system};
use nova_usb_driver::MANIFEST as USB_DRIVER;

use crate::graphics::Graphics;

#[global_allocator]
static HEAP: Heap = Heap::new();

/// Pagine che restano a questo programma.
const OWN_PAGES: u64 = 1000;
const STACK_PAGES: u32 = 128;
/// Tempo concesso al driver di ogni disco, che può dover ripartire.
const DISK_TIMEOUT: Duration = Duration::from_secs(30);
/// Tempo concesso a una chiavetta, dopo che i driver sono pronti.
const USB_TIMEOUT: Duration = Duration::from_secs(20);
const USB_RETRY: Duration = Duration::from_millis(100);
/// Tempo concesso a un disco USB appena collegato, quando l'utente cerca dove copiare.
const EXTERNAL_TIMEOUT: Duration = Duration::from_secs(3);
/// L'assistente può avere una scrittura in corso.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(30);

macro_rules! log {
    ($($argument:tt)*) => {
        // Il registro serve a capire che cosa è successo: un errore non deve fermare il programma.
        let _ = nova_rt::log_format(format_args!($($argument)*));
    };
}

mod graphics;
mod speech;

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
    let result = Resources::receive(kernel).and_then(|resources| run(&resources));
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
    let mut graphics = Graphics::new(resources, &devices)?;
    let mut count = 0;
    let mut controllers = 0;
    let mut usb_controllers = 0;
    for Owned { device, .. } in resources.devices().iter() {
        let identity = identity(device)?;
        count += u8::from(DISK_DRIVER.suitability(identity).is_some());
        controllers += u8::from(SATA_DRIVER.suitability(identity).is_some());
        usb_controllers += u8::from(USB_DRIVER.suitability(identity).is_some());
    }
    if controllers > 0 {
        add_driver(&devices, resources, "driver-sata", &SATA_DRIVER)?;
    }
    if usb_controllers > 0 {
        add_driver(&devices, resources, "driver-usb", &USB_DRIVER)?;
    }

    let pages = resources.pages.saturating_sub(OWN_PAGES + DEVICE_PAGES);
    let assistant = match &mut graphics {
        // Prima dei dischi: l'utente vede qualcosa mentre si attendono quelli lenti.
        Some(graphics) => graphics.start_assistant(pages)?,
        None => Child::start(
            rescue::MODULE,
            resources.program(rescue::MODULE)?,
            (pages, STACK_PAGES),
            Priority::Inherited,
            rescue::PROTOCOL,
            CLOSE_TIMEOUT,
        )?,
    };
    let mut has_medium = false;
    let abandoned = |news: News<'_>| {
        if !matches!(news, News::Added { .. }) {
            log!("Un disco non risponde");
        }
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
    // Resta aperto finché l'assistente lavora: il driver tiene per sé i dischi che nessuno usa.
    let mut usb = Usb {
        devices: &devices,
        controllers: usb_controllers,
        drivers: Vec::new(),
    };
    if !has_medium {
        usb.connect()?;
    }
    if let Some(medium) = find_usb_medium(&usb.drivers, graphics.as_mut())? {
        log!("Supporto trovato su un disco USB");
        assistant.send(rescue::MEDIUM, &[], Some(medium.0))?;
    }
    assistant.send(rescue::START, &[], None)?;
    attend(&mut usb, &assistant, graphics)
}

/// Driver dei controller USB, collegati quando servono.
struct Usb<'a> {
    devices: &'a Child,
    controllers: u8,
    drivers: Vec<Channel>,
}

impl Usb<'_> {
    fn connect(&mut self) -> Result<(), Error> {
        if self.drivers.is_empty() {
            let abandoned = |news: News<'_>| {
                if !matches!(news, News::Added { .. }) {
                    log!("Un driver USB non risponde");
                }
                Ok::<_, Error>(())
            };
            self.drivers = connect_all(
                self.devices,
                &USB_DRIVER,
                self.controllers,
                DISK_TIMEOUT,
                abandoned,
            )?;
        }
        Ok(())
    }

    /// Consegna all'assistente i dischi su cui l'utente può copiare. Un altro supporto non è tra questi.
    fn offer(&mut self, assistant: &Child) -> Result<(), Error> {
        self.connect()?;
        let end = nova_rt::now() + EXTERNAL_TIMEOUT;
        let mut count = 0;
        while count == 0 && nova_rt::now() < end {
            // Un disco che l'assistente ha appena chiuso può risultare ancora in uso.
            nova_rt::sleep(USB_RETRY)?;
            for disk in take_disks(&self.drivers) {
                if let Some(Found::Disk(disk)) = recognize(disk, true) {
                    count += 1;
                    assistant.send(rescue::EXTERNAL, &[], Some(disk.0))?;
                }
            }
        }
        log!("Dischi USB per l'assistente: {count}");
        assistant.send(rescue::FOUND, &[], None)
    }
}

/// Cerca il supporto tra i dischi USB, che possono comparire più tardi degli altri. Quelli che non lo sono restano
/// intatti: di solito sono chiavette con i file dell'utente.
fn find_usb_medium(
    drivers: &[Channel],
    mut graphics: Option<&mut Graphics<'_>>,
) -> Result<Option<Channel>, Error> {
    let end = nova_rt::now() + USB_TIMEOUT;
    let mut others = Vec::new();
    while !drivers.is_empty() && nova_rt::now() < end {
        for disk in take_disks(drivers) {
            match recognize(disk, false) {
                Some(Found::Medium(medium)) => return Ok(Some(medium)),
                // Finché il canale è aperto il driver non lo consegna di nuovo.
                Some(Found::Disk(disk)) => others.push(disk),
                None => {}
            }
        }
        if let Some(graphics) = &mut graphics {
            graphics.turn();
        }
        nova_rt::sleep(USB_RETRY).map_err(Error::Call)?;
    }
    Ok(None)
}

enum Found {
    /// Partizione del supporto, in sola lettura.
    Medium(Channel),
    Disk(Channel),
}

fn recognize(channel: Channel, has_medium: bool) -> Option<Found> {
    let mut disk = RemoteDisk::new(channel).ok()?;
    let sectors = disk.description().sectors;
    if disk.description().block != 1 {
        // La tabella sembrerebbe assente, e il disco vuoto.
        log!("Un disco con settori grandi non si può usare per il sistema");
        return None;
    }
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

/// Attende l'assistente, controllando anche il gestore dei dispositivi e il servizio grafico.
fn attend(
    usb: &mut Usb<'_>,
    assistant: &Child,
    mut graphics: Option<Graphics<'_>>,
) -> Result<Outcome, Error> {
    let devices = usb.devices;
    // L'assistente senza schermo chiude il canale appena ha ricevuto tutto.
    let mut is_listening = true;
    loop {
        if let Some(outcome) = assistant.outcome()? {
            return Ok(outcome);
        }
        while is_listening {
            match assistant.news(&mut []) {
                Ok(Some(request)) if request.kind == rescue::FIND => {
                    if let Err(error) = usb.offer(assistant) {
                        log!("Dischi USB non consegnati: {error:?}");
                    }
                }
                Ok(None) => break,
                _ => is_listening = false,
            }
        }
        let mut data = [0; MAX_NEWS];
        while let Some(mut received) = devices.news(&mut data)? {
            let news = read_news(&mut received, &data)?.ok_or(Error::Reply)?;
            if let Some(graphics) = &mut graphics {
                graphics.note(&news);
            }
            if !matches!(news, News::Added { .. }) {
                // Chi lo usa se ne accorge dal suo canale.
                log!("Un dispositivo non risponde più");
            }
        }
        let mut timeout = None;
        let mut handles = Vec::from(assistant.handles());
        if !is_listening {
            handles.truncate(1);
        }
        handles.extend(devices.handles());
        if let Some(graphics) = &mut graphics {
            timeout = graphics.turn();
        }
        if let Some(graphics) = &graphics {
            handles.extend(graphics.handles());
        }
        match wait(&handles, timeout) {
            Ok(_) | Err(CallError::TimedOut) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

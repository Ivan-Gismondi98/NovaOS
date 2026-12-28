//! Collega l'assistente ai dischi, che riceve da `nova-rescue`, e al servizio grafico.
//!
//! Dischi e supporto appartengono a un thread a parte: la schermata risponde anche durante la copia.

use std::os::nova::take_service;
use std::process::exit;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use nova_block_client::RemoteDisk;
use nova_display_client::Door;
use nova_filesystem::{Disk, DiskError};
use nova_install_medium::Medium;
use nova_install_plan::{Content, Mode, Plan, Sizes};
use nova_installer::Source;
use nova_partition::{Guid, SECTOR};
use nova_rt::ipc::{Channel, Handle};
use nova_supervision::rescue;

use crate::setup::{BORDER, Computer, Drive, End, Failure, News, Setup};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
/// Il servizio grafico può dover ripartire: intanto l'installazione prosegue.
const DISPLAY_LIMIT: Duration = Duration::from_secs(60);
const DISPLAY_DELAY: Duration = Duration::from_millis(200);
/// Tabelle delle partizioni e blocchi del filesystem stanno anche nello stack.
const STACK: usize = 512 << 10;

pub struct Options {
    /// Lo stesso disegno su ogni processore, ma più lento: serve alle prove.
    pub portable: bool,
}

macro_rules! log {
    ($($argument:tt)*) => {
        // Il registro serve a capire che cosa è successo: un errore non deve fermare il programma.
        let _ = nova_rt::log_format(format_args!($($argument)*));
    };
}

struct Remote(RemoteDisk);

impl Disk for Remote {
    fn sectors(&self) -> u64 {
        self.0.description().sectors
    }

    fn is_read_only(&self) -> bool {
        self.0.description().read_only
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.0.read(sector, target).map_err(|_| DiskError)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.0.write(sector, source).map_err(|_| DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.0.flush().map_err(|_| DiskError)
    }
}

enum Order {
    Look,
    Install(usize, Box<Plan>),
}

struct System {
    orders: Sender<Order>,
    news: Receiver<News>,
}

impl System {
    fn order(&self, order: Order) {
        // Il thread finisce solo con il programma.
        if self.orders.send(order).is_err() {
            log!("Il lavoro sui dischi si è interrotto");
            exit(1);
        }
    }
}

impl Computer for System {
    fn look(&mut self) {
        self.order(Order::Look);
    }

    fn take_news(&mut self) -> Option<News> {
        self.news.try_recv().ok()
    }

    fn install(&mut self, number: usize, plan: &Plan) {
        self.order(Order::Install(number, Box::new(plan.clone())));
    }

    fn end(&mut self, end: End) {
        exit(match end {
            End::Restart => rescue::RESTART_CODE as i32,
            End::ShutDown => 0,
        })
    }
}

/// Accompagna l'installazione. Finisce solo quando l'utente riavvia o spegne.
pub fn run(options: &Options) -> Result<(), Box<dyn std::error::Error>> {
    let service = |name: &str| {
        let channel = take_service(name).and_then(Handle::from_raw).map(Channel);
        channel.ok_or_else(|| format!("servizio {name} assente"))
    };
    let door = Door(service(nova_display_client::SERVICE)?);
    let owner = service(rescue::MODULE)?;
    let (orders, received) = channel();
    let (sender, news) = channel();
    orders.send(Order::Look)?;
    thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || work(&owner, &received, &sender))?;
    let mut setup = Setup::new(Box::new(System { orders, news }));
    let place = nova_ui::Center { border: BORDER };
    let mut connect = || {
        let end = Instant::now() + DISPLAY_LIMIT;
        loop {
            match door.open() {
                Err(nova_display_client::Error::Unavailable) if Instant::now() < end => {
                    thread::sleep(DISPLAY_DELAY);
                }
                result => return result,
            }
        }
    };
    let result = nova_ui::run_centered(&mut connect, place, options.portable, &mut setup);
    if let Err(error) = &result {
        log!("Assistente senza schermo: {error}");
    }
    result
}

/// Tutto ciò che serve per installare, letto dal supporto e controllato.
struct Release {
    medium: Remote,
    description: Medium,
    selector: Vec<u8>,
    head: Vec<u8>,
    sizes: Sizes,
}

fn work(owner: &Channel, orders: &Receiver<Order>, news: &Sender<News>) {
    let tell = |event| {
        if news.send(event).is_err() {
            exit(1);
        }
    };
    let Some((medium, mut disks)) = receive(owner) else {
        log!("Dischi non ricevuti");
        return tell(News::Failed(Failure::Medium));
    };
    let release = medium.ok_or("assente".into()).and_then(open);
    let mut release = match release {
        Ok(release) => release,
        Err(error) => {
            log!("Supporto non utilizzabile: {error}");
            return tell(News::Failed(Failure::Medium));
        }
    };
    for order in orders {
        match order {
            Order::Look => tell(News::Drives(examine(&mut disks, &release.sizes))),
            Order::Install(number, plan) => {
                let result = match disks.get_mut(number) {
                    Some(disk) => install(disk, &plan, &mut release, &tell),
                    None => Err(Failure::Refused),
                };
                tell(match result {
                    Ok(version) => News::Installed(version),
                    Err(failure) => News::Failed(failure),
                });
            }
        }
    }
}

fn receive(owner: &Channel) -> Option<(Option<Remote>, Vec<Remote>)> {
    let mut medium = None;
    let mut disks = Vec::new();
    loop {
        let received = owner.receive(&mut [], TIMEOUT).ok()?;
        let [handle, ..] = received.handles;
        let disk = handle.map(|handle| RemoteDisk::new(Channel(handle)).map(Remote));
        match (received.protocol, received.kind, disk) {
            (rescue::PROTOCOL, rescue::MEDIUM, Some(disk)) => medium = disk.ok(),
            // Un disco che non risponde non si può scegliere.
            (rescue::PROTOCOL, rescue::DISK, Some(disk)) => disks.extend(disk),
            (rescue::PROTOCOL, rescue::START, None) => return Some((medium, disks)),
            _ => return None,
        }
    }
}

fn open(mut medium: Remote) -> Result<Release, String> {
    let failed = |error| format!("{error:?}");
    let description = Medium::read(&mut medium).map_err(failed)?;
    let selector = description.read_selector(&mut medium).map_err(failed)?;
    let mut content = description.open_system(&mut medium);
    let mut head = vec![0; nova_system_image::PREFIX];
    if !content.fill(&mut head) {
        return Err("immagine incompleta".into());
    }
    let prefix = head.first_chunk().ok_or("immagine incompleta")?;
    let length = nova_system_image::head_length(prefix).map_err(|error| format!("{error:?}"))?;
    head.resize(length, 0);
    if !content.fill(&mut head[nova_system_image::PREFIX..]) {
        return Err("immagine incompleta".into());
    }
    drop(content);
    // La firma si controlla prima di proporre qualcosa all'utente.
    let image = nova_system_image::Image::parse(&head, &description.key);
    let image = image.map_err(|error| format!("{error:?}"))?;
    let bytes = |blocks: u32| u64::from(blocks) * nova_system_image::BLOCK as u64;
    let [boot, system] = image.parts.map(bytes);
    Ok(Release {
        sizes: Sizes::for_system(boot, system),
        medium,
        selector,
        head,
        description,
    })
}

fn examine(disks: &mut [Remote], sizes: &Sizes) -> Vec<Drive> {
    let mut drives = Vec::new();
    for (number, disk) in disks.iter_mut().enumerate() {
        if disk.is_read_only() {
            continue;
        }
        let sectors = disk.sectors();
        let found = nova_install_plan::inspect(sectors, |sector, target| disk.read(sector, target));
        let Ok(found) = found else {
            log!("Un disco non è leggibile");
            continue;
        };
        let has_nova = match &found.content {
            Content::Partitions(table) => {
                let mut partitions = table.partitions.iter().flatten();
                partitions.any(|partition| partition.kind == nova_boot_slots::STATE_PARTITION)
            }
            _ => false,
        };
        let plan = |mode| Plan::new(found.clone(), mode, sizes, identifier);
        drives.push(Drive {
            number,
            bytes: sectors.saturating_mul(SECTOR as u64),
            has_nova,
            whole: plan(Mode::WholeDisk),
            beside: plan(Mode::FreeSpace),
        });
    }
    log!("Dischi esaminati: {}", drives.len());
    drives
}

fn install(
    disk: &mut Remote,
    plan: &Plan,
    release: &mut Release,
    tell: &dyn Fn(News),
) -> Result<nova_boot_slots::Version, Failure> {
    use nova_installer::Error;

    let source = Source {
        efi: &release.selector,
        head: &release.head,
        key: &release.description.key,
    };
    let folders: Vec<_> = release
        .description
        .folders
        .iter()
        .map(String::as_str)
        .collect();
    let mut content = release.description.open_system(&mut release.medium);
    // L'intestazione è già in memoria.
    let mut skipped = vec![0; release.head.len()];
    if !content.fill(&mut skipped) {
        return Err(Failure::Medium);
    }
    let read = |target: &mut [u8]| content.fill(target);
    let mut last = None;
    let show = |done: u64, total: u64| {
        let percent = done.saturating_mul(100) / total.max(1);
        if last != Some(percent) {
            last = Some(percent);
            tell(News::Progress { done, total });
        }
    };
    log!("Installazione confermata");
    match nova_installer::install(disk, plan, &source, &folders, read, now, show) {
        Ok(version) => {
            let [major, minor, patch] = version;
            log!("NOVA OS installato: {major}.{minor}.{patch}");
            Ok(version)
        }
        Err(error) => {
            log!("Installazione non riuscita: {error:?}");
            Err(match error {
                Error::Changed => Failure::Changed,
                Error::Image(_) => Failure::Medium,
                Error::Size | Error::Table => Failure::Refused,
                _ => Failure::Interrupted,
            })
        }
    }
}

fn identifier() -> Guid {
    let mut bytes = [0; 16];
    if let Err(error) = nova_rt::random(&mut bytes) {
        // Il piano rifiuta un identificatore nullo.
        log!("Numeri casuali assenti: {error:?}");
        return Guid([0; 16]);
    }
    // Versione 4, variante RFC 9562. I primi tre gruppi sono scritti al contrario.
    bytes[7] = bytes[7] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    Guid(bytes)
}

fn now() -> u64 {
    nova_rt::date().map_or(0, |date| date.as_secs())
}

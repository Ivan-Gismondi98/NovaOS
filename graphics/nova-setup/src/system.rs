//! Collega l'assistente ai dischi, che riceve da `nova-rescue`, e al servizio grafico.
//!
//! Dischi e supporto appartengono a un thread a parte: la schermata risponde anche durante la copia.

use std::cell::RefCell;
use std::os::nova::take_service;
use std::process::exit;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use nova_block_client::RemoteDisk;
use nova_boot_slots::Version;
use nova_display_client::Door;
use nova_encrypted_volume::Cost;
use nova_filesystem::{Disk, DiskError};
use nova_install_medium::Medium;
use nova_install_plan::{Content, Mode, Plan, Refusal, Sizes};
use nova_installer::{Data, Encryption, Source};
use nova_partition::{Guid, SECTOR};
use nova_recovery::{Destination, Report};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_supervision::rescue;
use zeroize::Zeroizing;

use crate::repair::{Documents, Existing, Fix, Trouble};
use crate::save::{Place, Saved};
use crate::secrets::Secrets;
use crate::setup::{BORDER, Computer, Drive, End, Failure, News, Setup};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
/// Il servizio grafico può dover ripartire: intanto l'installazione prosegue.
const DISPLAY_LIMIT: Duration = Duration::from_secs(60);
const DISPLAY_DELAY: Duration = Duration::from_millis(200);
/// Tabelle delle partizioni e blocchi del filesystem stanno anche nello stack.
const STACK: usize = 512 << 10;
/// Quanto spesso si aggiorna ciò che si è copiato.
const SHOW_EVERY: Duration = Duration::from_millis(500);
const PAGE: u64 = 4096;
/// Parte della memoria libera che si può usare per provare una frase: un quarto.
const MEMORY_SHARE: u64 = 4;
/// Byte del nome di un volume.
const MAX_NAME: usize = 96;

pub struct Options {
    /// Lo stesso disegno su ogni processore, ma più lento: serve alle prove.
    pub portable: bool,
    /// Chiave di recupero dei dati cifrati. Solo le prove ne usano una già nota.
    pub recovery_key: fn() -> Option<Zeroizing<String>>,
}

/// Una chiave di recupero diversa ogni volta.
pub fn new_recovery_key() -> Option<Zeroizing<String>> {
    nova_encrypted_volume::new_recovery_key(random).ok()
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
    Install(usize, Box<Plan>, Option<Secrets>),
    Unlock(usize, Zeroizing<String>),
    Check(usize),
    Fix(usize, Fix),
    Find,
    Save(usize, usize),
}

struct System {
    orders: Sender<Order>,
    news: Receiver<News>,
    recovery_key: fn() -> Option<Zeroizing<String>>,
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

    fn recovery_key(&mut self) -> Option<Zeroizing<String>> {
        (self.recovery_key)()
    }

    fn install(&mut self, number: usize, plan: &Plan, secrets: Option<Secrets>) {
        self.order(Order::Install(number, Box::new(plan.clone()), secrets));
    }

    fn unlock_documents(&mut self, number: usize, secret: Zeroizing<String>) {
        self.order(Order::Unlock(number, secret));
    }

    fn check_documents(&mut self, number: usize) {
        self.order(Order::Check(number));
    }

    fn fix(&mut self, number: usize, fix: Fix) {
        self.order(Order::Fix(number, fix));
    }

    fn find_places(&mut self) {
        self.order(Order::Find);
    }

    fn save_documents(&mut self, number: usize, place: usize) {
        self.order(Order::Save(number, place));
    }

    fn end(&mut self, end: End) {
        exit(match end {
            End::Restart => rescue::RESTART_CODE as i32,
            End::ShutDown => 0,
        })
    }
}

/// Accompagna l'installazione o la riparazione. Finisce solo quando l'utente riavvia o spegne.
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
    let mut setup = Setup::new(Box::new(System {
        orders,
        news,
        recovery_key: options.recovery_key,
    }));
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
    /// Presente se il computer non ha il firmware UEFI.
    old_start: Option<Vec<u8>>,
    head: Vec<u8>,
    sizes: Sizes,
    version: Version,
}

/// Un disco, con ciò che l'utente ne ha visto: le correzioni si rifiutano se intanto è cambiato.
struct Examined {
    disk: Remote,
    report: Option<Report>,
}

fn work(owner: &Channel, orders: &Receiver<Order>, news: &Sender<News>) {
    let tell = |event| {
        if news.send(event).is_err() {
            exit(1);
        }
    };
    let Some((medium, disks, has_uefi)) = receive(owner) else {
        log!("Dischi non ricevuti");
        return tell(News::Failed(Failure::Medium));
    };
    let release = medium
        .ok_or("assente".into())
        .and_then(|medium| open(medium, has_uefi));
    let mut release = match release {
        Ok(release) => release,
        Err(error) => {
            log!("Supporto non utilizzabile: {error}");
            return tell(News::Failed(Failure::Medium));
        }
    };
    let mut disks: Vec<_> = disks
        .into_iter()
        .map(|disk| Examined { disk, report: None })
        .collect();
    // Aperti solo tra la scelta e la copia: prima e dopo si possono togliere.
    let mut places = Vec::new();
    for order in orders {
        match order {
            Order::Look => tell(News::Drives(examine(&mut disks, &release))),
            Order::Install(number, plan, secrets) => {
                let result = match disks.get_mut(number) {
                    Some(disk) => install(&mut disk.disk, &plan, secrets, &mut release, &tell),
                    None => Err(Failure::Refused),
                };
                tell(match result {
                    Ok(version) => News::Installed(version),
                    Err(failure) => News::Failed(failure),
                });
            }
            Order::Unlock(number, secret) => {
                let disk = known(&mut disks, number);
                let result = unlock(disk, &secret);
                let drive = examine_or_describe(number, disk, &release);
                tell(News::Unlocked(result, Box::new(drive)));
            }
            Order::Check(number) => {
                let result = match disks.get_mut(number) {
                    Some(disk) => check(disk),
                    None => Err(Trouble::NotAllowed),
                };
                tell(News::Checked(result));
            }
            Order::Fix(number, fix) => {
                let disk = known(&mut disks, number);
                let result = repair(disk, fix, &mut release, &tell);
                // Anche dopo un errore: il disco può essere cambiato in parte.
                let drive = examine_or_describe(number, disk, &release);
                tell(News::Fixed(result, Box::new(drive)));
            }
            Order::Find => {
                // Chi li consegna deve trovarli liberi.
                places.clear();
                places = find(owner);
                tell(News::Places(
                    places.iter().map(External::describe).collect(),
                ));
            }
            Order::Save(number, place) => {
                let result = match (disks.get_mut(number), places.get_mut(place)) {
                    (Some(disk), Some(place)) => save(disk, place, &tell),
                    _ => Err(Trouble::NotAllowed),
                };
                places.clear();
                tell(News::Saved(result));
            }
        }
    }
}

/// Supporto, dischi e se il computer ha il firmware UEFI.
fn receive(owner: &Channel) -> Option<(Option<Remote>, Vec<Remote>, bool)> {
    let mut medium = None;
    let mut has_uefi = true;
    let mut disks = Vec::new();
    loop {
        let received = owner.receive(&mut [], TIMEOUT).ok()?;
        let [handle, ..] = received.handles;
        let disk = handle.map(|handle| RemoteDisk::new(Channel(handle)).map(Remote));
        match (received.protocol, received.kind, disk) {
            (rescue::PROTOCOL, rescue::MEDIUM, Some(disk)) => medium = disk.ok(),
            // Un disco che non risponde non si può scegliere.
            (rescue::PROTOCOL, rescue::DISK, Some(disk)) => disks.extend(disk),
            (rescue::PROTOCOL, rescue::WITHOUT_UEFI, None) => has_uefi = false,
            (rescue::PROTOCOL, rescue::START, None) => return Some((medium, disks, has_uefi)),
            _ => return None,
        }
    }
}

/// Volume di un disco USB. Più volumi dello stesso disco lo usano a turno.
struct External {
    disk: Rc<RefCell<Remote>>,
    destination: Destination,
    name: String,
}

impl External {
    fn describe(&self) -> Place {
        let partition = self.destination.partition;
        Place {
            name: self.name.clone(),
            bytes: partition.sectors.saturating_mul(SECTOR as u64),
            free: self.destination.space.map(|space| space.free),
        }
    }
}

/// Chiede i dischi USB e ne elenca i volumi. Un disco che non si legge manca.
fn find(owner: &Channel) -> Vec<External> {
    let mut request = Message {
        protocol: rescue::PROTOCOL,
        kind: rescue::FIND,
        ..Message::default()
    };
    if let Err(error) = owner.send(&mut request, TIMEOUT) {
        log!("Dischi USB non chiesti: {error:?}");
        return Vec::new();
    }
    let mut found = Vec::new();
    while let Ok(received) = owner.receive(&mut [], TIMEOUT) {
        let [handle, ..] = received.handles;
        let (rescue::EXTERNAL, Some(handle)) = (received.kind, handle) else {
            break;
        };
        let Ok(mut disk) = RemoteDisk::new(Channel(handle)).map(Remote) else {
            continue;
        };
        let Ok(destinations) = nova_recovery::destinations(&mut disk) else {
            continue;
        };
        let names: Vec<_> = destinations
            .iter()
            .map(|Destination { partition, .. }| {
                let read = |sector, data: &mut [u8]| disk.read(partition.first + sector, data);
                nova_volume_name::volume_name(partition.sectors, MAX_NAME, read)
            })
            .collect();
        let disk = Rc::new(RefCell::new(disk));
        let volumes = destinations.into_iter().zip(names);
        found.extend(volumes.map(|(destination, name)| External {
            disk: Rc::clone(&disk),
            destination,
            name,
        }));
    }
    log!("Dischi USB trovati: {}", found.len());
    found
}

/// Copia i documenti dopo che l'utente ha scelto dove.
fn save(examined: &mut Examined, place: &External, tell: &dyn Fn(News)) -> Result<Saved, Trouble> {
    let Examined { disk, report } = examined;
    let report = report.as_ref().ok_or(Trouble::NotAllowed)?;
    log!("Copia dei documenti richiesta");
    let mut target = place.disk.borrow_mut();
    let mut last = Instant::now();
    let mut waiting = 0;
    let mut show = |bytes| {
        waiting += bytes;
        if last.elapsed() >= SHOW_EVERY {
            tell(News::Copied(std::mem::take(&mut waiting)));
            last = Instant::now();
        }
    };
    let to = (&mut *target, &place.destination);
    let saved = nova_recovery::save_documents(disk, report, to, now, &mut show).map_err(trouble)?;
    let rescued = &saved.rescued;
    log!("Documenti copiati: {} file", rescued.files);
    Ok(Saved {
        files: rescued.files,
        bytes: rescued.bytes,
        to_check: rescued.items.len() as u64
            + rescued.unlisted
            + u64::from(!rescued.is_current && rescued.items.is_empty()),
        too_large: rescued.too_large,
        folder: saved.folder,
    })
}

fn open(mut medium: Remote, has_uefi: bool) -> Result<Release, String> {
    let failed = |error| format!("{error:?}");
    let description = Medium::read(&mut medium).map_err(failed)?;
    let selector = description.read_selector(&mut medium).map_err(failed)?;
    let old_start = if has_uefi {
        None
    } else {
        Some(description.read_old_start(&mut medium).map_err(failed)?)
    };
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
    let version = image.version;
    let bytes = |blocks: u32| u64::from(blocks) * nova_system_image::BLOCK as u64;
    let [boot, system] = image.parts.map(bytes);
    Ok(Release {
        sizes: Sizes::for_system(boot, system),
        version,
        medium,
        selector,
        old_start,
        head,
        description,
    })
}

impl Release {
    /// Legge dall'inizio il sistema da copiare. `None` se il supporto non si legge più.
    fn with_content<T>(
        &mut self,
        tell: &dyn Fn(News),
        action: impl FnOnce(
            &Source<'_>,
            &mut dyn FnMut(&mut [u8]) -> bool,
            &mut dyn FnMut(u64, u64),
        ) -> T,
    ) -> Option<T> {
        let source = Source {
            efi: &self.selector,
            head: &self.head,
            key: &self.description.key,
            old_start: self.old_start.as_deref(),
        };
        let mut content = self.description.open_system(&mut self.medium);
        // L'intestazione è già in memoria.
        let mut skipped = vec![0; self.head.len()];
        if !content.fill(&mut skipped) {
            return None;
        }
        let mut last = None;
        let mut show = |done: u64, total: u64| {
            let percent = done.saturating_mul(100) / total.max(1);
            if last != Some(percent) {
                last = Some(percent);
                tell(News::Progress { done, total });
            }
        };
        Some(action(
            &source,
            &mut |target| content.fill(target),
            &mut show,
        ))
    }
}

fn examine(disks: &mut [Examined], release: &Release) -> Vec<Drive> {
    let numbered = disks.iter_mut().enumerate();
    let drives: Vec<_> = numbered
        .filter_map(|(number, disk)| examine_one(number, disk, release))
        .collect();
    log!("Dischi esaminati: {}", drives.len());
    drives
}

fn known(disks: &mut [Examined], number: usize) -> &mut Examined {
    let Some(disk) = disks.get_mut(number) else {
        log!("Disco sconosciuto");
        exit(1);
    };
    disk
}

/// Come [`examine_one`], anche se il disco non si può più usare.
fn examine_or_describe(number: usize, disk: &mut Examined, release: &Release) -> Drive {
    examine_one(number, disk, release).unwrap_or_else(|| Drive {
        number,
        bytes: disk.disk.sectors().saturating_mul(SECTOR as u64),
        has_nova: false,
        existing: None,
        whole: Err(Refusal::Table),
        beside: Err(Refusal::Table),
    })
}

/// `None` se il disco non si può usare.
fn examine_one(number: usize, examined: &mut Examined, release: &Release) -> Option<Drive> {
    let disk = &mut examined.disk;
    let before = examined.report.take();
    if disk.is_read_only() {
        return None;
    }
    let sectors = disk.sectors();
    let found = nova_install_plan::inspect(sectors, |sector, target| disk.read(sector, target));
    let Ok(found) = found else {
        log!("Un disco non è leggibile");
        return None;
    };
    let has_nova = match &found.content {
        Content::Partitions(table) => {
            let mut partitions = table.partitions.iter().flatten();
            partitions.any(|partition| partition.kind == nova_boot_slots::STATE_PARTITION)
        }
        _ => false,
    };
    if has_nova {
        examined.report = nova_recovery::inspect(disk)
            .inspect_err(|error| {
                log!("NOVA OS non riconosciuto: {error:?}");
            })
            .ok();
    }
    if let Some((report, before)) = examined.report.as_mut().zip(before) {
        report.keep_open(disk, &before);
    }
    let existing = examined.report.as_ref().map(|report| {
        let state = report.state.as_ref();
        Existing {
            is_table_damaged: report.is_table_damaged(),
            active: state.map(|state| state.system(state.active()).version),
            // Senza firmware UEFI non c'è chi sceglie la versione: si avvia sempre la prima.
            previous: report.previous().filter(|_| release.old_start.is_none()),
            has_documents: report.has_data,
            is_encrypted: report.is_encrypted,
            is_locked: report.is_locked(),
            available: release.version,
        }
    });
    let plan = |mode| Plan::new(found.clone(), mode, &release.sizes, identifier);
    let mut beside = plan(Mode::FreeSpace);
    if release.old_start.is_some() && beside != Err(Refusal::Table) {
        beside = Err(Refusal::Firmware);
    }
    Some(Drive {
        number,
        bytes: sectors.saturating_mul(SECTOR as u64),
        has_nova,
        existing,
        whole: plan(Mode::WholeDisk),
        beside,
    })
}

fn trouble(error: nova_recovery::Error) -> Trouble {
    use nova_recovery::Error;

    log!("Riparazione non riuscita: {error:?}");
    match error {
        Error::Changed => Trouble::Changed,
        Error::WrongSecret => Trouble::Secret,
        Error::Memory => Trouble::Memory,
        Error::Data(nova_recovery::DataError::Target(_)) => Trouble::Place,
        Error::Missing | Error::NotAllowed | Error::Encrypted | Error::Data(_) => {
            Trouble::NotAllowed
        }
        Error::Install(
            nova_installer::Error::Size
            | nova_installer::Error::Table
            | nova_installer::Error::Shared,
        ) => {
            Trouble::NotAllowed
        }
        Error::Disk | Error::Install(_) => Trouble::Disk,
    }
}

/// Prova una frase. I documenti restano aperti finché il disco non cambia o il programma non finisce.
fn unlock(examined: &mut Examined, secret: &str) -> Result<(), Trouble> {
    let Examined { disk, report } = examined;
    let report = report.as_mut().ok_or(Trouble::NotAllowed)?;
    // Qui non serve altra memoria: solo un po' a chi disegna la finestra.
    let memory = u32::try_from(free_memory() / 4 * 3).unwrap_or(u32::MAX);
    nova_recovery::unlock(disk, report, secret.as_bytes(), memory).map_err(trouble)?;
    log!("Documenti cifrati aperti");
    Ok(())
}

fn check(examined: &mut Examined) -> Result<Documents, Trouble> {
    let Examined { disk, report } = examined;
    let report = report.as_ref().ok_or(Trouble::NotAllowed)?;
    let found = nova_recovery::check_data(disk, report).map_err(trouble)?;
    let losses = if found.is_repairable() {
        nova_recovery::Losses::default()
    } else {
        nova_recovery::data_losses(disk, report, now).map_err(trouble)?
    };
    let documents = Documents::new(found.total(), &losses);
    let (problems, losses) = (documents.problems, documents.losses.len());
    log!("Documenti controllati: {problems} problemi, {losses} irrecuperabili");
    Ok(documents)
}

/// Esegue una correzione che l'utente ha appena confermato.
fn repair(
    examined: &mut Examined,
    fix: Fix,
    release: &mut Release,
    tell: &dyn Fn(News),
) -> Result<Fix, Trouble> {
    let Examined { disk, report } = examined;
    let report = report.as_ref().ok_or(Trouble::NotAllowed)?;
    log!("Correzione confermata: {fix:?}");
    match fix {
        Fix::Table => {
            nova_recovery::restore_table(disk, report).map_err(trouble)?;
            // Insieme alla tabella si perde anche il programma che la precede.
            if let Some(program) = &release.old_start {
                nova_recovery::restore_old_start(disk, program).map_err(trouble)?;
            }
        }
        Fix::Documents => {
            let outcome = nova_recovery::repair_data(disk, report, now).map_err(trouble)?;
            if !outcome.left.is_clean() {
                log!("Documenti non corretti: {:?}", outcome.left.problems());
                return Err(Trouble::Losses);
            }
        }
        Fix::Previous => {
            nova_recovery::switch(disk, report).map_err(trouble)?;
        }
        Fix::System => {
            let result = release.with_content(tell, |source, read, show| {
                nova_recovery::reinstall(disk, report, source, read, show)
            });
            result.ok_or(Trouble::Disk)?.map_err(trouble)?;
        }
    }
    log!("Correzione riuscita: {fix:?}");
    Ok(fix)
}

fn install(
    disk: &mut Remote,
    plan: &Plan,
    secrets: Option<Secrets>,
    release: &mut Release,
    tell: &dyn Fn(News),
) -> Result<Version, Failure> {
    use nova_installer::Error;

    log!("Installazione confermata");
    let folders = release.description.folders.clone();
    let folders: Vec<_> = folders.iter().map(String::as_str).collect();
    let mut random = random;
    let encryption = match &secrets {
        Some(secrets) => {
            // Prima di toccare il disco: potrebbe mancare la memoria.
            let cost = cost().ok_or(Failure::Refused)?;
            log!(
                "Dati da cifrare: {} MiB, {} passaggi",
                cost.memory >> 10,
                cost.passes
            );
            Some(Encryption {
                phrase: secrets.phrase.as_bytes(),
                recovery: secrets.recovery.as_bytes(),
                cost,
                random: &mut random,
            })
        }
        None => None,
    };
    let data = Data {
        folders: &folders,
        encryption,
    };
    let result = release.with_content(tell, |source, read, show| {
        nova_installer::install(disk, plan, source, data, read, now, show)
    });
    match result.ok_or(Failure::Medium)? {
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
                Error::Size | Error::Table | Error::Shared => Failure::Refused,
                _ => Failure::Interrupted,
            })
        }
    }
}

fn random(data: &mut [u8]) -> Result<(), DiskError> {
    nova_rt::random(data).map_err(|_| DiskError)
}

/// Quanto deve costare provare una frase su questo computer. `None` se la memoria non basta.
fn cost() -> Option<Cost> {
    // All'accensione serve la stessa memoria, e altri programmi ne occupano già.
    let memory = u32::try_from(free_memory() / MEMORY_SHARE).unwrap_or(u32::MAX);
    let start = Instant::now();
    Cost::for_this_computer(memory, || start.elapsed()).ok()
}

/// In KiB.
fn free_memory() -> u64 {
    nova_rt::process::own_usage().map_or(0, |usage| {
        usage.limit.saturating_sub(usage.pages) * PAGE / 1024
    })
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

//! Assistente di prova: installa NOVA OS su un disco vuoto e ripara un'installazione danneggiata.
//!
//! Non chiede conferme, quindi serve solo a `tools/nova-dev`, con dischi virtuali. **Non modifica un disco
//! con altri contenuti.** Quello vero mostrerà il piano e attenderà la scelta dell'utente.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_block_client::RemoteDisk;
use nova_fat::FatFileSystem;
use nova_filesystem::{Disk, DiskError};
use nova_install_medium::Medium;
use nova_install_plan::{Content, Mode, Plan, Sizes};
use nova_installer::Source;
use nova_partition::Guid;
use nova_recovery::{Damage, Losses};
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle};
use nova_supervision::rescue::{DISK, MEDIUM, PROTOCOL, RESTART_CODE, START, WITHOUT_UEFI};
use nova_vfs::FileSystem;

#[global_allocator]
static HEAP: Heap = Heap::new();

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));

macro_rules! log {
    ($($argument:tt)*) => {
        let _ = nova_rt::log_format(format_args!($($argument)*));
    };
}

nova_rt::entry_point!(start);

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

extern "C" fn start(_: u64, _: u64, channel: u64) -> ! {
    let Some(owner) = Handle::from_raw(channel).map(Channel) else {
        panic!("canale iniziale assente");
    };
    let mut medium = None;
    let mut disks = Vec::new();
    let mut has_uefi = true;
    loop {
        let received = match owner.receive(&mut [], TIMEOUT) {
            Ok(received) => received,
            Err(error) => panic!("dischi non ricevuti: {error:?}"),
        };
        let [handle, ..] = received.handles;
        let open = |handle| match RemoteDisk::new(Channel(handle)) {
            Ok(disk) => Remote(disk),
            Err(error) => panic!("disco non utilizzabile: {error:?}"),
        };
        match (received.protocol, received.kind, handle) {
            (PROTOCOL, MEDIUM, Some(handle)) => medium = Some(open(handle)),
            (PROTOCOL, DISK, Some(handle)) => disks.push(open(handle)),
            (PROTOCOL, WITHOUT_UEFI, None) => has_uefi = false,
            (PROTOCOL, START, None) => break,
            _ => panic!("richiesta inattesa"),
        }
    }
    // Con due dischi, quello vuoto riceve i dati recuperati dall'altro.
    let target = match disks.len() {
        2 => disks.iter_mut().position(is_blank),
        _ => None,
    };
    let target = target.map(|index| disks.remove(index));
    let (Some(mut medium), [disk]) = (medium, disks.as_mut_slice()) else {
        panic!("servono un supporto e un solo disco, oppure anche uno vuoto");
    };
    assert!(
        medium.is_read_only() && medium.write(0, &[0; 512]).is_err(),
        "supporto modificabile"
    );
    if let Err(problem) = work(&mut medium, disk, target, has_uefi) {
        panic!("operazione non riuscita: {problem:?}");
    }
    nova_rt::exit(RESTART_CODE)
}

#[derive(Debug)]
#[expect(dead_code, reason = "compare nel registro")]
enum Problem {
    Medium(nova_install_medium::Error),
    Recovery(nova_recovery::Error),
    /// Restano danni che non si possono correggere senza perdere qualcosa.
    Data(nova_recovery::DataReport),
    Install(nova_installer::Error),
    Plan(nova_install_plan::Refusal),
    Image(nova_system_image::ImageError),
    /// L'elenco di ciò che si perderebbe non è quello atteso.
    Losses(Losses),
    /// Il disco su cui copiare non funziona.
    Target(nova_vfs::Error),
    /// Il disco contiene altro.
    Occupied,
    Source,
    Disk,
}

fn is_blank(disk: &mut Remote) -> bool {
    let found =
        nova_install_plan::inspect(disk.sectors(), |sector, target| disk.read(sector, target));
    found.is_ok_and(|found| found.content == Content::Blank)
}

fn work(
    medium: &mut Remote,
    disk: &mut Remote,
    target: Option<Remote>,
    has_uefi: bool,
) -> Result<(), Problem> {
    let description = Medium::read(medium).map_err(Problem::Medium)?;
    let selector = description.read_selector(medium).map_err(Problem::Medium)?;
    let old_start = if has_uefi {
        None
    } else {
        Some(
            description
                .read_old_start(medium)
                .map_err(Problem::Medium)?,
        )
    };
    let mut content = description.open_system(medium);
    let mut head = vec![0; nova_system_image::PREFIX];
    if !content.fill(&mut head) {
        return Err(Problem::Source);
    }
    let prefix = head.first_chunk().ok_or(Problem::Source)?;
    let length = nova_system_image::head_length(prefix).map_err(Problem::Image)?;
    head.resize(length, 0);
    if !content.fill(&mut head[nova_system_image::PREFIX..]) {
        return Err(Problem::Source);
    }
    let source = Source {
        efi: &selector,
        head: &head,
        key: &description.key,
        old_start: old_start.as_deref(),
    };

    match nova_recovery::inspect(disk) {
        Ok(mut report) => {
            if report.is_table_damaged() {
                nova_recovery::restore_table(disk, &report).map_err(Problem::Recovery)?;
                report = nova_recovery::inspect(disk).map_err(Problem::Recovery)?;
                log!("Tabella delle partizioni ricostruita");
                if let Some(program) = &old_start {
                    nova_recovery::restore_old_start(disk, program).map_err(Problem::Recovery)?;
                }
            }
            resolve_losses(disk, &report, target)?;
            let data = nova_recovery::repair_data(disk, &report, now).map_err(Problem::Recovery)?;
            if !data.left.is_clean() {
                return Err(Problem::Data(data.left));
            }
            if !data.found.is_clean() {
                log!("Dati riparati: {:?}", data.found.problems());
                report = nova_recovery::inspect(disk).map_err(Problem::Recovery)?;
            }
            let read = |target: &mut [u8]| content.fill(target);
            let version = nova_recovery::reinstall(disk, &report, &source, read, show);
            let [major, minor, patch] = version.map_err(Problem::Recovery)?;
            log!("NOVA OS reinstallato: {major}.{minor}.{patch}");
        }
        Err(nova_recovery::Error::Missing) => {
            let read = |target: &mut [u8]| content.fill(target);
            let version = install(disk, &source, &description.folders, read)?;
            let [major, minor, patch] = version;
            log!("NOVA OS installato: {major}.{minor}.{patch}");
        }
        Err(error) => return Err(Problem::Recovery(error)),
    }
    Ok(())
}

/// Controlla ciò che si perderebbe, lo copia in `target` ed elimina le parti irrecuperabili di un file, come se
/// l'utente avesse prima rifiutato e poi accettato.
fn resolve_losses(
    disk: &mut Remote,
    report: &nova_recovery::Report,
    target: Option<Remote>,
) -> Result<(), Problem> {
    let losses = nova_recovery::data_losses(disk, report, now).map_err(Problem::Recovery)?;
    if losses == Losses::default() {
        return Ok(());
    }
    let ([loss], Some(target)) = (&losses.list[..], target) else {
        return Err(Problem::Losses(losses));
    };
    let ([path], Damage::Content { .. }) = (&loss.paths[..], &loss.damage) else {
        return Err(Problem::Losses(losses));
    };
    let path = String::from_utf8_lossy(&path.bytes);
    log!("Si perderebbe solo {path}: {:?}", loss.damage);

    let target = nova_fat::format_exfat(target, 1, "").map_err(Problem::Target)?;
    let mut target = FatFileSystem::mount_to_change(target, now).map_err(Problem::Target)?;
    let folder = target.root();
    let place: (&mut dyn FileSystem, _) = (&mut target, folder);
    let rescued = nova_recovery::rescue_data(disk, report, place, now, &mut |_| ());
    let rescued = rescued.map_err(Problem::Recovery)?;
    target.unmount().map_err(Problem::Target)?;
    log!(
        "Recuperati su un altro disco: {} file, {} byte, {} da controllare",
        rescued.files,
        rescued.bytes,
        rescued.items.len()
    );

    // Nessuna conferma: la riparazione si rifiuta.
    let refused = nova_recovery::repair_data(disk, report, now).map_err(Problem::Recovery)?;
    // Conferma negata: si è vista solo l'anteprima.
    nova_recovery::preview_data(disk, report, loss, now).map_err(Problem::Recovery)?;
    let after = nova_recovery::data_losses(disk, report, now).map_err(Problem::Recovery)?;
    if refused.left.is_repairable() || after != losses {
        return Err(Problem::Losses(after));
    }
    log!("Senza conferma il disco non cambia");
    let operation = nova_recovery::eliminate_data(disk, report, loss.clone().confirm(), now);
    let operation = operation.map_err(Problem::Recovery)?;
    log!("Eliminato con conferma: {operation}");
    let again = nova_recovery::eliminate_data(disk, report, loss.clone().confirm(), now);
    if again.is_ok() {
        return Err(Problem::Losses(losses));
    }
    log!("Una conferma vale una volta sola");
    Ok(())
}

fn install(
    disk: &mut Remote,
    source: &Source<'_>,
    folders: &[String],
    content: impl FnMut(&mut [u8]) -> bool,
) -> Result<nova_boot_slots::Version, Problem> {
    let found =
        nova_install_plan::inspect(disk.sectors(), |sector, target| disk.read(sector, target));
    let found = found.map_err(|_| Problem::Disk)?;
    if found.content != Content::Blank {
        return Err(Problem::Occupied);
    }
    // Il disco della prova è piccolo.
    const PART: u64 = 64 * nova_install_plan::ALIGNMENT;
    let sizes = Sizes {
        boot: PART,
        system: PART,
        data: PART,
    };
    let plan = Plan::new(found, Mode::WholeDisk, &sizes, identifier).map_err(Problem::Plan)?;
    let folders: Vec<_> = folders.iter().map(String::as_str).collect();
    let data = nova_installer::Data {
        folders: &folders,
        encryption: None,
    };
    nova_installer::install(disk, &plan, source, data, content, now, show).map_err(Problem::Install)
}

fn identifier() -> Guid {
    let mut bytes = [0; 16];
    if let Err(error) = nova_rt::random(&mut bytes) {
        panic!("numeri casuali assenti: {error:?}");
    }
    // Versione 4, variante RFC 9562. I primi tre gruppi sono scritti al contrario.
    bytes[7] = bytes[7] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    Guid(bytes)
}

fn now() -> u64 {
    nova_rt::date().map_or(0, |date| date.as_secs())
}

fn show(done: u64, total: u64) {
    const STEP: u64 = 16 << 20;
    if done.is_multiple_of(STEP) || done == total {
        log!("Copia: {} MiB su {}", done >> 20, total >> 20);
    }
}

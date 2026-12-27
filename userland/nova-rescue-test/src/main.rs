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
use core::arch::naked_asm;
use core::time::Duration;

use nova_block_client::RemoteDisk;
use nova_fat::FatFileSystem;
use nova_filesystem::{Disk, DiskError};
use nova_install_medium::Medium;
use nova_install_plan::{Content, Mode, Plan, Sizes};
use nova_installer::Source;
use nova_partition::Guid;
use nova_recovery::{Damage, Losses, Overlay};
use nova_rt::heap::Heap;
use nova_rt::ipc::{Channel, Handle};
use nova_supervision::rescue::{DISK, MEDIUM, PROTOCOL, RESTART_CODE, START};
use nova_vfs::FileSystem;

#[global_allocator]
static HEAP: Heap = Heap::new();

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));

macro_rules! log {
    ($($argument:tt)*) => {
        let _ = nova_rt::log_format(format_args!($($argument)*));
    };
}

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!("call {start}", "ud2", start = sym start)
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

extern "C" fn start(_: u64, _: u64, channel: u64) -> ! {
    let Some(owner) = Handle::from_raw(channel).map(Channel) else {
        panic!("canale iniziale assente");
    };
    let mut medium = None;
    let mut disks = Vec::new();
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
    if let Err(problem) = work(&mut medium, disk, target) {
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

fn work(medium: &mut Remote, disk: &mut Remote, target: Option<Remote>) -> Result<(), Problem> {
    let description = Medium::read(medium).map_err(Problem::Medium)?;
    let selector = description.read_selector(medium).map_err(Problem::Medium)?;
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
    };

    match nova_recovery::inspect(disk) {
        Ok(mut report) => {
            if report.is_table_damaged() {
                nova_recovery::restore_table(disk, &report).map_err(Problem::Recovery)?;
                report = nova_recovery::inspect(disk).map_err(Problem::Recovery)?;
                log!("Tabella delle partizioni ricostruita");
            }
            examine_losses(disk, &report, target)?;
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

/// Danneggia un file o una cartella soltanto in memoria: l'elenco deve indicare quello, e il disco vero restare intatto.
/// Poi copia il resto in `target`.
fn examine_losses(
    disk: &mut Remote,
    report: &nova_recovery::Report,
    target: Option<Remote>,
) -> Result<(), Problem> {
    let losses = nova_recovery::data_losses(disk, report, now).map_err(Problem::Recovery)?;
    if losses != Losses::default() {
        return Err(Problem::Losses(losses));
    }
    let mut copy = Overlay::new(disk);
    damage_file(&mut copy, report.parts.data.first).map_err(|_| Problem::Disk)?;
    let losses = nova_recovery::data_losses(&mut copy, report, now).map_err(Problem::Recovery)?;
    let [loss] = &losses.list[..] else {
        return Err(Problem::Losses(losses));
    };
    let ([path], Damage::Content { .. }) = (&loss.paths[..], &loss.damage) else {
        return Err(Problem::Losses(losses));
    };
    let path = String::from_utf8_lossy(&path.bytes);
    log!("Si perderebbe solo {path}: {:?}", loss.damage);

    let Some(target) = target else {
        return Ok(());
    };
    let target = nova_fat::format_exfat(target, 1).map_err(Problem::Target)?;
    let mut target = FatFileSystem::mount_to_change(target, now).map_err(Problem::Target)?;
    let folder = target.root();
    let place: (&mut dyn FileSystem, _) = (&mut target, folder);
    let rescued = nova_recovery::rescue_data(&mut copy, report, place, now, &mut |_| ());
    let rescued = rescued.map_err(Problem::Recovery)?;
    target.unmount().map_err(Problem::Target)?;
    log!(
        "Recuperati su un altro disco: {} file, {} byte, {} da controllare",
        rescued.files,
        rescued.bytes,
        rescued.items.len()
    );
    Ok(())
}

/// Rovina l'elenco dei blocchi del primo file, o cartella, dopo quelli interni.
fn damage_file(disk: &mut impl Disk, first: u64) -> Result<(), DiskError> {
    const BLOCK: usize = 4096;
    const FILE: usize = 256;
    const INTERNAL: usize = 11;
    let read = |disk: &mut _, block: u64| {
        let mut data = vec![0; BLOCK];
        Disk::read(disk, first + block * 8, &mut data).map(|()| data)
    };
    let groups = read(disk, 1)?;
    let table = groups[8..]
        .first_chunk()
        .map(|bytes| u32::from_le_bytes(*bytes));
    let table = u64::from(table.ok_or(DiskError)?);
    for index in 0..16 {
        let mut data = read(disk, table + index)?;
        let skipped = if index == 0 { INTERNAL } else { 0 };
        let mut files = data.as_chunks_mut::<FILE>().0.iter_mut().skip(skipped);
        if let Some(file) = files.find(|file| matches!(file[1] >> 4, 4 | 8)) {
            file[0x28..0x28 + 60].fill(0xff);
            return disk.write(first + (table + index) * 8, &data);
        }
    }
    Err(DiskError)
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
    nova_installer::install(disk, &plan, source, &folders, content, now, show)
        .map_err(Problem::Install)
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

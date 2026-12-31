//! Installazione di NOVA OS accanto a un altro sistema, su un disco che poi si avvia, e sua riparazione.
//!
//! Usa `boot/nova-installer` e `boot/nova-recovery`, con dimensioni ridotte: qui il disco è un file.

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use nova_boot_slots::{Slot, State, Status};
use nova_fat::FatFileSystem;
use nova_filesystem::{Disk, DiskError, Ext4FileSystem};
use nova_install_medium::MEDIUM_PARTITION;
use nova_install_plan::{Content, EFI_SYSTEM, Mode, Plan, Sizes};
use nova_installer::{Area, Data, Encryption, Source};
use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR};
use nova_system_image::Processor;
use nova_vfs::{FileSystem, Kind, Name, Position};

use crate::architecture::Architecture;
use crate::check::wait_for;
use crate::desktop::Script;
use crate::qmp::{self, Qmp};
use crate::scenario::{Devices, Medium};
use crate::{Error, disk, encrypted, external, image, installed, limine, volume};

const MIB: u64 = 1 << 20;
const SECTORS_PER_MIB: u64 = MIB / SECTOR as u64;
const DISK: u64 = 512 * SECTORS_PER_MIB;
/// Con le dimensioni di un'installazione vera. Lo stesso valore è in `graphics/nova-desktop-test`, `examples/scrivania/setup.rs`.
const LARGE_DISK: u64 = 20 * 1024 * SECTORS_PER_MIB;
/// Disco troppo piccolo, che l'assistente non deve toccare.
const SMALL_DISK: u32 = 2;
/// Il sistema già presente.
const OTHER: Partition = Partition {
    kind: LINUX_DATA,
    id: Guid::new(0xe1),
    first: SECTORS_PER_MIB,
    sectors: 8 * SECTORS_PER_MIB,
};
const PATTERN: u8 = 0x5a;
const SIZES: Sizes = Sizes {
    boot: 64 * SECTORS_PER_MIB,
    system: 64 * SECTORS_PER_MIB,
    data: 64 * SECTORS_PER_MIB,
};
/// Volume del sistema, come si trova nell'immagine firmata.
const SYSTEM_VOLUME: &str = "sistema.img";
/// Disco su cui il supporto copia i dati, e file che deve trovarci.
const RESCUE_DISK: u32 = 2;
const RESCUED: [&str; 2] = ["prova del recupero", "lettera.txt"];
/// File di cui si perde il contenuto.
const DAMAGED: &str = "rovinato.txt";
const VERSION: [u32; 3] = [1, 0, 0];
/// Frasi, prima e dopo il cambio, chiave di recupero e utente dello scenario `installazione-cifrata`: gli stessi di `graphics/nova-desktop-test`.
const OLD_PHRASE: &str = "otto gatti sul tetto";
const NEW_PHRASE: &str = "nove cani al sole";
const RECOVERY: &str = "7KQ2-M9XV-4TBD-R8HN-C3WF-6JYP-5GSZ";
const USER: &str = "mario";

pub(crate) struct Image {
    file: File,
    sectors: u64,
}

impl Disk for Image {
    fn sectors(&self) -> u64 {
        self.sectors
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let position = sector * SECTOR as u64;
        self.file
            .read_exact_at(target, position)
            .map_err(|_| DiskError)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        let position = sector * SECTOR as u64;
        self.file
            .write_all_at(source, position)
            .map_err(|_| DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

/// Il sistema da installare, firmato con la chiave di prova.
pub(crate) struct Release {
    selector: Vec<u8>,
    head: Vec<u8>,
    /// Ciò che nell'immagine del sistema segue l'intestazione.
    content: Vec<u8>,
    /// Cartelle da creare tra i dati.
    folders: Vec<String>,
}

impl Release {
    /// `boot_image` è il volume di avvio già legato, con `image::seal`, a `system_volume`. Lo segue quello del programma
    /// di scelta.
    pub(crate) fn build(
        (boot_image, selector): (&Path, &Path),
        system_volume: &Path,
        data: &Path,
        processor: Processor,
    ) -> Result<Self, Error> {
        let parts = [fs::read(boot_image)?, fs::read(system_volume)?];
        let mut head = nova_system_image::build(
            VERSION,
            processor,
            [&parts[0], &parts[1]],
            &volume::system_key(),
        )
        .map_err(|error| format!("immagine non creata: {error:?}"))?;
        let prefix = head.first_chunk().ok_or("immagine non valida")?;
        let length = nova_system_image::head_length(prefix)
            .map_err(|error| format!("immagine non valida: {error:?}"))?;
        let content = head.split_off(length);
        Ok(Self {
            selector: fs::read(selector)?,
            head,
            content,
            folders: folders(data)?,
        })
    }

    fn folders(&self) -> Vec<&str> {
        self.folders.iter().map(String::as_str).collect()
    }

    /// Esegue un piano già controllato.
    /// Con `is_encrypted` i dati si aprono con le frasi delle prove.
    pub(crate) fn install(
        &self,
        disk: &mut Image,
        plan: &Plan,
        is_encrypted: bool,
    ) -> Result<(), Error> {
        let source = Source {
            efi: &self.selector,
            head: &self.head,
            key: &volume::system_key().public(),
            old_start: None,
        };
        let content = reader(&self.content);
        let mut source_of_noise = File::open("/dev/urandom")?;
        let mut random = |data: &mut [u8]| source_of_noise.read_exact(data).map_err(|_| DiskError);
        let data = Data {
            folders: &self.folders(),
            encryption: is_encrypted.then_some(Encryption {
                phrase: OLD_PHRASE.as_bytes(),
                recovery: RECOVERY.as_bytes(),
                cost: encrypted::COST,
                random: &mut random,
            }),
        };
        nova_installer::install(disk, plan, &source, data, content, now, |_, _| ())
            .map_err(|error| format!("installazione non riuscita: {error:?}"))?;
        Ok(())
    }
}

/// Prepara il disco di un altro sistema e ci installa NOVA OS. Se richiesto lo danneggia e poi lo ripara,
/// oppure lascia che lo faccia il supporto di installazione, che si trova su un secondo disco.
pub(crate) fn create(
    directory: &Path,
    boot_image: &Path,
    programs: &[(&str, PathBuf)],
    devices: Devices,
    architecture: Architecture,
) -> Result<(), Error> {
    let [system, data] = if devices == Devices::Blank(Medium::Encrypted) {
        let parts =
            volume::separate_desktop(directory, programs, Script::EncryptedSetup, architecture)?;
        remove_files(&parts[1])?;
        parts
    } else {
        volume::separate_contents(directory, programs, architecture)?
    };
    let system_volume = directory.join(SYSTEM_VOLUME);
    volume::format_sealed(&system, &system_volume, SIZES.system * SECTOR as u64)?;
    let boot = directory.join("avvio.img");
    image::seal(boot_image, &system_volume, &boot)?;
    let release = Release::build(
        (&boot, &image::selector_path(boot_image)),
        &system_volume,
        &data,
        architecture.processor(),
    )?;
    if devices.has_medium() {
        let system = [&release.head[..], &release.content].concat();
        let output_dir = boot_image.parent().ok_or("percorso non valido")?;
        let old_start = limine::old_start(output_dir)?;
        let content = nova_install_medium::build(
            volume::system_key().public(),
            &release.folders(),
            [&release.selector, &old_start],
            &system,
        );
        let content = content.ok_or("supporto non creato")?;
        create_medium(
            directory,
            &fs::read(image::medium_path(boot_image))?,
            content,
        )?;
        // Lo stesso supporto serve a tutti i computer.
        limine::add_old_start(output_dir, &disk::path(directory, 1))?;
    }

    if matches!(devices, Devices::Blank(_)) && devices.has_assistant() {
        create_disk(directory, SMALL_DISK)?;
        let mut disk = create_empty(&disk::path(directory, 0), LARGE_DISK)?;
        return occupy(&mut disk);
    }
    let mut disk = create_disk(directory, 0)?;
    if matches!(devices, Devices::Blank(_)) {
        return Ok(());
    }
    // Resti di altri dati nello spazio libero.
    for sector in (OTHER.first..DISK).step_by(4 * SECTORS_PER_MIB as usize) {
        write(&mut disk, sector, &[0xa5; SECTOR])?;
    }
    occupy(&mut disk)?;

    let found = nova_install_plan::inspect(DISK, |sector, target| disk.read(sector, target))
        .map_err(|_| "disco non letto")?;
    let mut next = 0x20;
    let plan = Plan::new(found, Mode::FreeSpace, &SIZES, || {
        next += 1;
        Guid::new(next)
    })
    .map_err(|refusal| format!("piano rifiutato: {refusal:?}"))?;
    if plan.steps().iter().any(|step| step.is_destructive()) {
        return Err("il piano cancella dei dati".into());
    }
    let is_encrypted = devices == Devices::Damaged(Medium::Encrypted);
    release.install(&mut disk, &plan, is_encrypted)?;
    match devices {
        Devices::Repaired => repair(&mut disk, &release)?,
        Devices::Damaged(medium) => {
            // Vuoto, per i dati recuperati. L'assistente con le finestre non lo tocca, e copia su una chiavetta.
            create_disk(directory, RESCUE_DISK)?;
            if matches!(medium, Medium::Disk | Medium::Old) {
                add_files(&mut disk)?;
            } else {
                change_data(&mut disk, is_encrypted, add_letter)?;
                external::create_stick(directory, 0, (STICK_NAME, STICK), NOTE)?;
            }
            change_data(&mut disk, is_encrypted, damage_data)?;
            damage(&mut disk)?;
        }
        _ => {}
    }
    Ok(())
}

/// Il sistema già presente su un disco.
fn occupy(disk: &mut Image) -> Result<(), Error> {
    let other = vec![PATTERN; OTHER.sectors as usize * SECTOR];
    write(disk, OTHER.first, &other)?;
    let sectors = disk.sectors;
    let result = nova_partition::create(sectors, Guid::new(0xe0), &[OTHER], |sector, data| {
        disk.write(sector, data)
    });
    result.map_err(|error| format!("tabella delle partizioni non creata: {error:?}").into())
}

fn create_disk(directory: &Path, index: u32) -> Result<Image, Error> {
    create_empty(&disk::path(directory, index), DISK)
}

pub(crate) fn open(path: &Path) -> Result<Image, Error> {
    let file = File::open(path)?;
    let sectors = file.metadata()?.len() / SECTOR as u64;
    Ok(Image { file, sectors })
}

pub(crate) fn open_to_change(path: &Path) -> Result<Image, Error> {
    let file = File::options().read(true).write(true).open(path)?;
    let sectors = file.metadata()?.len() / SECTOR as u64;
    Ok(Image { file, sectors })
}

/// Senza firmware UEFI il computer parte solo dal primo disco: al prossimo avvio è quello interno, come se la persona avesse
/// tolto il supporto.
pub(crate) fn start_from_disk(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "Computer senza firmware UEFI", end)?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    qmp.ask(r#"{"execute":"qom-set","arguments":{"path":"/machine/peripheral/unita0","property":"bootindex","value":0}}"#)?;
    Ok(())
}

/// Un disco vuoto. Il file occupa solo lo spazio delle parti scritte.
pub(crate) fn create_empty(path: &Path, sectors: u64) -> Result<Image, Error> {
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(true);
    let file = options.open(path)?;
    file.set_len(sectors * SECTOR as u64)?;
    Ok(Image { file, sectors })
}

/// Disco con il supporto: la partizione da cui parte il computer e quella con il sistema da installare.
fn create_medium(directory: &Path, boot: &[u8], mut content: Vec<u8>) -> Result<(), Error> {
    content.resize(content.len().next_multiple_of(MIB as usize), 0);
    let mut disk = create_disk(directory, 1)?;
    let boot_partition = Partition {
        kind: EFI_SYSTEM,
        id: Guid::new(0xf1),
        first: SECTORS_PER_MIB,
        sectors: (boot.len() / SECTOR) as u64,
    };
    let system = Partition {
        kind: MEDIUM_PARTITION,
        id: Guid::new(0xf2),
        first: boot_partition.first + boot_partition.sectors,
        sectors: (content.len() / SECTOR) as u64,
    };
    write(&mut disk, boot_partition.first, boot)?;
    write(&mut disk, system.first, &content)?;
    let partitions = [boot_partition, system];
    nova_partition::create(DISK, Guid::new(0xf0), &partitions, |sector, data| {
        disk.write(sector, data)
    })
    .map_err(|error| format!("supporto non creato: {error:?}").into())
}

fn reader(mut content: &[u8]) -> impl FnMut(&mut [u8]) -> bool {
    move |target| content.read_exact(target).is_ok()
}

/// Rovina tutto ciò che serve all'avvio.
fn damage(disk: &mut Image) -> Result<(), Error> {
    let report = nova_recovery::inspect(disk);
    let parts = report
        .map_err(|error| format!("disco non riconosciuto: {error:?}"))?
        .parts;
    write(disk, 0, &[0; 34 * SECTOR])?;
    for partition in [parts.efi, parts.state]
        .iter()
        .chain(parts.systems.iter().flatten())
    {
        write(disk, partition.first, &[0xa5; 64 * SECTOR])?;
    }
    Ok(())
}

/// Contenuto del file da recuperare, più lungo di una singola lettura.
fn letter() -> Vec<u8> {
    (0..700_001_u32).map(|at| (at / 251) as u8).collect()
}

/// Documento di un utente, e la cartella che lo contiene tra quelle di tutti.
const LETTER: [&str; 2] = ["1099", "lettera.txt"];
/// File che si trova già sulla chiavetta.
const NOTE: (&str, &str) = ("nota.txt", "di qualcun altro\n");
/// Nome e spazio libero compaiono in `graphics/nova-desktop-test`, `examples/scrivania/setup.rs`.
const STICK_NAME: &str = "COPIE";
const STICK: u64 = 64 * MIB;

/// Una partizione dei dati, o ciò che contiene se è cifrata.
fn change_data(
    disk: &mut Image,
    is_encrypted: bool,
    change: impl FnOnce(&mut dyn Disk) -> Result<(), Error>,
) -> Result<(), Error> {
    let report = nova_recovery::inspect(disk);
    let report = report.map_err(|error| format!("disco non riconosciuto: {error:?}"))?;
    let mut area = Area::new(disk, report.parts.data);
    if is_encrypted {
        change(&mut encrypted::decrypt(&mut area, OLD_PHRASE)?)
    } else {
        change(&mut &mut area)
    }
}

fn add_letter(disk: &mut dyn Disk) -> Result<(), Error> {
    let failed = |error| format!("documento non aggiunto: {error:?}");
    let mut files = Ext4FileSystem::mount(Borrowed(disk), now).map_err(failed)?;
    let name = |name: &'static str| Name::new(name.as_bytes()).map_err(failed);
    let root = files.root();
    let homes = files.find(root, name(nova_recovery::HOMES)?);
    let [folder, file] = LETTER;
    let folder = files.create(homes.map_err(failed)?.node, name(folder)?, Kind::Directory);
    let file = files.create(folder.map_err(failed)?.node, name(file)?, Kind::File);
    files
        .write(file.map_err(failed)?.node, 0, &letter())
        .map_err(failed)?;
    Ok(files.unmount().map_err(failed)?)
}

/// Sulla chiavetta ci sono i documenti copiati, e solo quelli, oltre a ciò che c'era.
pub(crate) fn check_saved(directory: &Path) -> Result<(), Error> {
    let failed = |error| format!("chiavetta non leggibile: {error:?}");
    let mut disk = open(&external::path(directory, 0))?;
    let volume = Partition {
        first: SECTORS_PER_MIB,
        sectors: STICK / SECTOR as u64,
        ..OTHER
    };
    let mut area = Area::read_only(&mut disk, volume);
    let mut files = FatFileSystem::mount(&mut area).map_err(failed)?;
    let mut found = Vec::new();
    let mut folders = vec![(String::new(), files.root())];
    while let Some((path, folder)) = folders.pop() {
        let mut names = Vec::new();
        files
            .list(folder, Position::Start, &mut |name, node, kind| {
                let name = String::from_utf8_lossy(name.bytes());
                names.push((format!("{path}/{name}"), node, kind));
                true
            })
            .map_err(failed)?;
        for (path, node, kind) in names {
            if kind == Kind::Directory {
                folders.push((path, node));
                continue;
            }
            let length = files.info(node).map_err(failed)?.length;
            let mut data = vec![0; length as usize];
            files.read(node, 0, &mut data).map_err(failed)?;
            found.push((path, data));
        }
    }
    found.sort();
    let [folder, file] = LETTER;
    let copy = "/Documenti di NOVA OS";
    let (content, homes) = (nova_recovery::CONTENT, nova_recovery::HOMES);
    let expected = [
        format!("{copy}/{content}/{homes}/{folder}/{file}"),
        format!("{copy}/{}", nova_recovery::REPORT),
        format!("/{}", NOTE.0),
    ];
    let paths: Vec<_> = found.iter().map(|(path, _)| path.clone()).collect();
    if paths != expected {
        return Err(format!("sulla chiavetta ci sono {paths:?}").into());
    }
    if found[0].1 != letter() || found[2].1 != NOTE.1.as_bytes() {
        return Err("un file sulla chiavetta è diverso dall'originale".into());
    }
    Ok(())
}

/// Aggiunge ai dati un file da recuperare, e uno che non si legge più.
fn add_files(disk: &mut Image) -> Result<(), Error> {
    let failed = |error| format!("file non aggiunto ai dati: {error:?}");
    let report = nova_recovery::inspect(disk);
    let data = report
        .map_err(|error| format!("disco non riconosciuto: {error:?}"))?
        .parts
        .data;
    let mut area = Area::new(disk, data);
    let mut files = Ext4FileSystem::mount(&mut area, now).map_err(failed)?;
    let [folder, file] = RESCUED.map(|name| Name::new(name.as_bytes()));
    let root = files.root();
    let folder = files.create(root, folder.map_err(failed)?, Kind::Directory);
    let folder = folder.map_err(failed)?.node;
    let file = files.create(folder, file.map_err(failed)?, Kind::File);
    let file = file.map_err(failed)?.node;
    files.write(file, 0, &letter()).map_err(failed)?;
    let name = Name::new(DAMAGED.as_bytes()).map_err(failed)?;
    let damaged = files.create(folder, name, Kind::File);
    let damaged = damaged.map_err(failed)?.node;
    files.write(damaged, 0, &letter()).map_err(failed)?;
    files.unmount().map_err(failed)?;

    // Le descrizioni dei file stanno nella tabella indicata all'inizio del secondo blocco, e contengono al byte 40
    // l'elenco dei blocchi.
    const BLOCK: usize = 4096;
    const FILE: u64 = 256;
    let content = content(disk, &data)?;
    let table = content[BLOCK + 8..]
        .first_chunk()
        .ok_or("tabella assente")?;
    let start = u64::from(u32::from_le_bytes(*table)) * BLOCK as u64 + (damaged.0 - 1) * FILE + 40;
    let sector = start / SECTOR as u64;
    let mut raw = [0; SECTOR];
    disk.read(data.first + sector, &mut raw)
        .map_err(|_| "disco non letto")?;
    let at = (start % SECTOR as u64) as usize;
    raw[at..at + 60].fill(0xff);
    write(disk, data.first + sector, &raw)
}

/// Controlla che il file sia stato copiato sull'altro disco, con il rapporto.
pub(crate) fn check_rescued(directory: &Path) -> Result<(), Error> {
    let failed = |error| format!("dati recuperati non trovati: {error:?}");
    let disk = open(&disk::path(directory, RESCUE_DISK))?;
    let mut files = FatFileSystem::mount(disk).map_err(failed)?;
    let mut read = |path: &[&str]| {
        let mut node = files.root();
        let mut length = 0;
        for name in path {
            let found = files.find(node, Name::new(name.as_bytes())?)?;
            (node, length) = (found.node, found.length);
        }
        let mut data = vec![0; length as usize];
        files.read(node, 0, &mut data).map(|_| data)
    };
    let [folder, file] = RESCUED;
    if read(&[nova_recovery::CONTENT, folder, file]).map_err(failed)? != letter() {
        return Err("il file recuperato è diverso dall'originale".into());
    }
    let report = read(&[nova_recovery::REPORT]).map_err(failed)?;
    let report = String::from_utf8(report)?;
    if !report.contains("rovinato.txt: copiati 0 byte") {
        return Err(format!("rapporto del recupero inatteso: {report}").into());
    }
    Ok(())
}

/// Cancella le mappe dello spazio libero dei dati: usandoli così, i file nuovi coprirebbero quelli esistenti.
fn damage_data(disk: &mut dyn Disk) -> Result<(), Error> {
    const BLOCK: usize = 4096;
    const SECTORS: u64 = (BLOCK / SECTOR) as u64;
    // Le posizioni delle due mappe stanno all'inizio del secondo blocco.
    let mut block = [0; BLOCK];
    disk.read(SECTORS, &mut block)
        .map_err(|_| "dati non letti")?;
    for map in block[..8].as_chunks().0 {
        let sector = u64::from(u32::from_le_bytes(*map)) * SECTORS;
        disk.write(sector, &[0; BLOCK])
            .map_err(|_| "dati non scritti")?;
    }
    Ok(())
}

/// Un disco di qualunque tipo.
struct Borrowed<'a>(&'a mut dyn Disk);

impl Disk for Borrowed<'_> {
    fn sectors(&self) -> u64 {
        self.0.sectors()
    }

    fn is_read_only(&self) -> bool {
        self.0.is_read_only()
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.0.read(sector, target)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.0.write(sector, source)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.0.flush()
    }
}

/// Danneggia il disco e poi lo ricostruisce. I dati non devono cambiare.
fn repair(disk: &mut Image, release: &Release) -> Result<(), Error> {
    let failed = |error| format!("riparazione non riuscita: {error:?}");
    let data = nova_recovery::inspect(disk).map_err(failed)?.parts.data;
    let before = content(disk, &data)?;
    damage(disk)?;

    let report = nova_recovery::inspect(disk).map_err(failed)?;
    if !report.is_table_damaged() || report.state.is_some() || !report.has_data {
        return Err(format!("diagnosi errata: {report:?}").into());
    }
    nova_recovery::restore_table(disk, &report).map_err(failed)?;
    let report = nova_recovery::inspect(disk).map_err(failed)?;
    let source = Source {
        efi: &release.selector,
        head: &release.head,
        key: &volume::system_key().public(),
        old_start: None,
    };
    let system = reader(&release.content);
    nova_recovery::reinstall(disk, &report, &source, system, |_, _| ()).map_err(failed)?;
    if content(disk, &data)? != before {
        return Err("la riparazione ha modificato i dati".into());
    }
    Ok(())
}

fn write(disk: &mut Image, sector: u64, data: &[u8]) -> Result<(), Error> {
    disk.write(sector, data)
        .map_err(|_| "disco non scritto".into())
}

/// Cartelle da creare tra i dati, ognuna dopo quella che la contiene. All'inizio non ci sono file.
fn folders(data: &Path) -> Result<Vec<String>, Error> {
    let mut folders = Vec::new();
    let mut next = vec![String::new()];
    while let Some(parent) = next.pop() {
        for entry in fs::read_dir(data.join(&parent))? {
            let entry = entry?;
            let name = entry.file_name();
            let path = Path::new(&parent).join(name);
            let path = path.to_str().ok_or("nome non valido")?.to_owned();
            if !entry.file_type()?.is_dir() {
                return Err(format!("i dati iniziali contengono il file {path}").into());
            }
            folders.push(path.clone());
            next.push(path);
        }
    }
    Ok(folders)
}

/// Un sistema appena installato ha solo cartelle vuote: applicazioni e scelte arrivano da chi lo usa.
fn remove_files(data: &Path) -> Result<(), Error> {
    let applications = data.join("programmi/applicazioni");
    fs::remove_dir_all(&applications)?;
    fs::create_dir(&applications)?;
    let mut next = vec![data.to_path_buf()];
    while let Some(folder) = next.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                next.push(entry.path());
            } else {
                fs::remove_file(entry.path())?;
            }
        }
    }
    Ok(())
}

/// Controlla che NOVA OS si sia avviato dal disco e che l'altro sistema, se c'era, sia intatto.
pub(crate) fn check(directory: &Path, has_other: bool) -> Result<(), Error> {
    let data = check_system(directory, has_other)?;
    volume::check_filesystem(&data)?;
    installed::check_operations(&data, &["NOVA sessione-terminata ospite riuscita"])
}

/// Come [`check`], con i dati cifrati: dal disco non si legge nulla, e con la chiave di recupero si trova ciò che la prova
/// ha fatto.
pub(crate) fn check_encrypted(directory: &Path) -> Result<(), Error> {
    let data = check_system(directory, false)?;
    for (phrase, is_valid) in [(OLD_PHRASE, false), (NEW_PHRASE, true)] {
        if encrypted::is_opened_by(&data, phrase)? != is_valid {
            return Err(format!("la frase «{phrase}» doveva essere valida: {is_valid}").into());
        }
    }
    encrypted::reveal(
        &data,
        RECOVERY,
        &[USER, "NOVA sessione-terminata", "lost+found"],
    )?;
    volume::check_filesystem(&data)?;
    installed::check_operations(&data, &["NOVA sessione-terminata mario riuscita"])
}

/// Dopo la riparazione guidata i documenti sono ancora cifrati, a posto e con la stessa frase.
pub(crate) fn check_mended(directory: &Path) -> Result<(), Error> {
    let data = check_system(directory, true)?;
    encrypted::reveal(&data, OLD_PHRASE, &[LETTER[1], "lost+found"])?;
    volume::check_filesystem(&data)
}

/// Controlla tutto tranne i dati, di cui restituisce una copia.
fn check_system(directory: &Path, has_other: bool) -> Result<PathBuf, Error> {
    let mut disk = open(&disk::path(directory, 0))?;
    let sectors = disk.sectors;
    let found = nova_install_plan::inspect(sectors, |sector, target| disk.read(sector, target))
        .map_err(|_| "disco non letto")?;
    let Content::Partitions(table) = found.content else {
        return Err("tabella delle partizioni non leggibile".into());
    };
    let partitions: Vec<_> = table.partitions.into_iter().flatten().collect();
    if table.from_backup || (partitions.first() == Some(&OTHER)) != has_other {
        return Err(format!("partizioni inattese: {partitions:?}").into());
    }
    if has_other && content(&disk, &OTHER)?.iter().any(|byte| *byte != PATTERN) {
        return Err("i dati dell'altro sistema sono cambiati".into());
    }

    let find = |id| {
        let mut partitions = partitions.iter();
        let found = partitions.find(|partition| partition.id == id);
        found.ok_or("partizione mancante")
    };
    let is_state = |partition: &&Partition| partition.kind == nova_boot_slots::STATE_PARTITION;
    let first = partitions
        .iter()
        .find(is_state)
        .ok_or("stato mancante")?
        .first;
    let state = State::read(|sector, data: &mut [u8; SECTOR]| disk.read(first + sector, data))
        .map_err(|error| format!("stato delle versioni non letto: {error:?}"))?;
    let system = *state.system(Slot::A);
    if state.active() != Slot::A || system.status != Status::Confirmed || system.version != VERSION
    {
        return Err(format!("stato delle versioni inatteso: {state:?}").into());
    }
    // Il volume è in sola lettura: dopo l'uso è ancora quello firmato.
    let expected = fs::read(directory.join(SYSTEM_VOLUME))?;
    let volume = Partition {
        sectors: (expected.len() / SECTOR) as u64,
        ..*find(system.volume)?
    };
    if volume.sectors > find(system.volume)?.sectors || content(&disk, &volume)? != expected {
        return Err("il volume del sistema è cambiato".into());
    }
    let data = directory.join("dati.img");
    extract(&disk, find(state.data)?, &data)?;
    Ok(data)
}

/// Dopo l'installazione con l'assistente il disco troppo piccolo è ancora vuoto.
pub(crate) fn check_untouched(directory: &Path) -> Result<(), Error> {
    let disk = open(&disk::path(directory, SMALL_DISK))?;
    let whole = Partition {
        first: 0,
        sectors: disk.sectors,
        ..OTHER
    };
    if content(&disk, &whole)?.iter().any(|byte| *byte != 0) {
        return Err("il disco che non era stato scelto è cambiato".into());
    }
    Ok(())
}

/// Copia una partizione in un file, senza occupare spazio per le parti vuote.
fn extract(disk: &Image, partition: &Partition, path: &Path) -> Result<(), Error> {
    let target = create_empty(path, partition.sectors)?.file;
    let mut block = vec![0; MIB as usize];
    let empty = block.clone();
    for index in 0..partition.sectors / SECTORS_PER_MIB {
        let position = index * MIB;
        let start = partition.first * SECTOR as u64;
        disk.file.read_exact_at(&mut block, start + position)?;
        if block != empty {
            target.write_all_at(&block, position)?;
        }
    }
    Ok(())
}

fn content(disk: &Image, partition: &Partition) -> Result<Vec<u8>, Error> {
    let mut content = vec![0; partition.sectors as usize * SECTOR];
    let position = partition.first * SECTOR as u64;
    disk.file.read_exact_at(&mut content, position)?;
    Ok(content)
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |time| time.as_secs())
}

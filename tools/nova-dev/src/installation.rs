//! Installazione di NOVA OS accanto a un altro sistema, su un disco che poi si avvia, e sua riparazione.
//!
//! Usa `boot/nova-installer` e `boot/nova-recovery`, con dimensioni ridotte: qui il disco è un file.

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use nova_boot_slots::{Slot, State, Status};
use nova_filesystem::{Disk, DiskError};
use nova_install_plan::{Content, Mode, Plan, Sizes};
use nova_installer::Source;
use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR};

use crate::{Error, disk, image, installed, volume};

const MIB: u64 = 1 << 20;
const SECTORS_PER_MIB: u64 = MIB / SECTOR as u64;
const DISK: u64 = 512 * SECTORS_PER_MIB;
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
const VERSION: [u32; 3] = [1, 0, 0];

struct Image(File);

impl Disk for Image {
    fn sectors(&self) -> u64 {
        DISK
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let position = sector * SECTOR as u64;
        self.0
            .read_exact_at(target, position)
            .map_err(|_| DiskError)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        let position = sector * SECTOR as u64;
        self.0.write_all_at(source, position).map_err(|_| DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

/// Prepara il disco di un altro sistema e ci installa NOVA OS. Se richiesto lo danneggia e poi lo ripara.
pub(crate) fn create(
    directory: &Path,
    boot_image: &Path,
    programs: &[(&str, PathBuf)],
    is_repaired: bool,
) -> Result<(), Error> {
    let [system, data] = volume::separate_contents(directory, programs)?;
    let system_volume = directory.join(SYSTEM_VOLUME);
    volume::format(&system, &system_volume, SIZES.system * SECTOR as u64)?;
    let parts = [fs::read(boot_image)?, fs::read(system_volume)?];
    let key = volume::system_key();
    let mut head = nova_system_image::build(VERSION, [&parts[0], &parts[1]], &key)
        .map_err(|error| format!("immagine non creata: {error:?}"))?;
    let prefix = head.first_chunk().ok_or("immagine non valida")?;
    let length = nova_system_image::head_length(prefix)
        .map_err(|error| format!("immagine non valida: {error:?}"))?;
    let content = head.split_off(length);

    let path = disk::path(directory, 0);
    let mut disk = Image(
        File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?,
    );
    disk.0.set_len(DISK * SECTOR as u64)?;
    // Resti di altri dati nello spazio libero.
    for sector in (OTHER.first..DISK).step_by(4 * SECTORS_PER_MIB as usize) {
        write(&mut disk, sector, &[0xa5; SECTOR])?;
    }
    let other = vec![PATTERN; OTHER.sectors as usize * SECTOR];
    write(&mut disk, OTHER.first, &other)?;
    nova_partition::create(DISK, Guid::new(0xe0), &[OTHER], |sector, data| {
        disk.write(sector, data)
    })
    .map_err(|error| format!("tabella delle partizioni non creata: {error:?}"))?;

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
    let folders = folders(&data)?;
    let folders: Vec<_> = folders.iter().map(String::as_str).collect();
    let source = Source {
        efi: &fs::read(image::selector_path(boot_image))?,
        head: &head,
        key: &key.public(),
    };
    nova_installer::install(
        &mut disk,
        &plan,
        &source,
        &folders,
        reader(&content),
        now,
        |_, _| (),
    )
    .map_err(|error| format!("installazione non riuscita: {error:?}"))?;
    if is_repaired {
        repair(&mut disk, &source, &content)?;
    }
    Ok(())
}

fn reader(mut content: &[u8]) -> impl FnMut(&mut [u8]) -> bool {
    move |target| content.read_exact(target).is_ok()
}

/// Rovina tutto ciò che serve all'avvio, poi lo ricostruisce. I dati non devono cambiare.
fn repair(disk: &mut Image, source: &Source<'_>, system: &[u8]) -> Result<(), Error> {
    let failed = |error| format!("riparazione non riuscita: {error:?}");
    let parts = nova_recovery::inspect(disk).map_err(failed)?.parts;
    let data = content(disk, &parts.data)?;
    write(disk, 0, &[0; 34 * SECTOR])?;
    for partition in [parts.efi, parts.state]
        .iter()
        .chain(parts.systems.iter().flatten())
    {
        write(disk, partition.first, &[0xa5; 64 * SECTOR])?;
    }

    let report = nova_recovery::inspect(disk).map_err(failed)?;
    if !report.is_table_damaged() || report.state.is_some() || !report.has_data {
        return Err(format!("diagnosi errata: {report:?}").into());
    }
    nova_recovery::restore_table(disk, &report).map_err(failed)?;
    let report = nova_recovery::inspect(disk).map_err(failed)?;
    nova_recovery::reinstall(disk, &report, source, reader(system), |_, _| ()).map_err(failed)?;
    if content(disk, &parts.data)? != data {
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

/// Controlla che NOVA OS si sia avviato dal disco e che l'altro sistema sia intatto.
pub(crate) fn check(directory: &Path) -> Result<(), Error> {
    let mut disk = Image(File::open(disk::path(directory, 0))?);
    let found = nova_install_plan::inspect(DISK, |sector, target| disk.read(sector, target))
        .map_err(|_| "disco non letto")?;
    let Content::Partitions(table) = found.content else {
        return Err("tabella delle partizioni non leggibile".into());
    };
    let partitions: Vec<_> = table.partitions.into_iter().flatten().collect();
    if table.from_backup || partitions.first() != Some(&OTHER) {
        return Err(format!("partizioni inattese: {partitions:?}").into());
    }
    if content(&disk, &OTHER)?.iter().any(|byte| *byte != PATTERN) {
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
    if content(&disk, find(system.volume)?)? != fs::read(directory.join(SYSTEM_VOLUME))? {
        return Err("il volume del sistema è cambiato".into());
    }
    let data = directory.join("dati.img");
    fs::write(&data, content(&disk, find(state.data)?)?)?;
    volume::check_filesystem(&data)?;
    installed::check_operations(&data, &["NOVA sessione-terminata ospite riuscita"])
}

fn content(disk: &Image, partition: &Partition) -> Result<Vec<u8>, Error> {
    let mut content = vec![0; partition.sectors as usize * SECTOR];
    let position = partition.first * SECTOR as u64;
    disk.0.read_exact_at(&mut content, position)?;
    Ok(content)
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |time| time.as_secs())
}

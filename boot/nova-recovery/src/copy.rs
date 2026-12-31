//! Copia dei documenti su un altro disco, prima di riparare o al posto di farlo.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use nova_boot_slots::STATE_PARTITION;
use nova_ext4_check::{Error as DataError, Rescued};
use nova_fat::FatFileSystem;
use nova_filesystem::{Disk, Ext4FileSystem, Now};
use nova_installer::Area;
use nova_partition::{LINUX_DATA, NTFS_DATA, Partition, Table, WINDOWS_DATA};
use nova_vfs::{Error as FileError, FileSystem, Kind, Name, Space};

use crate::{Error, Report};

/// Cartella dei dati con i documenti di tutti gli utenti. Il resto sono applicazioni e impostazioni del computer, tra cui
/// ciò che serve a controllare le password: non va lasciato su un disco che passa di mano in mano.
pub const HOMES: &str = "utenti";

/// Nome della copia. Le successive hanno un numero.
const COPY: &str = "Documenti di NOVA OS";
const MAX_COPIES: u32 = 1000;

/// Volume di un disco esterno su cui si può copiare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Destination {
    pub partition: Partition,
    /// Assente se il volume si può solo leggere, o se è danneggiato.
    pub space: Option<Space>,
}

/// Documenti copiati.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// Cartella principale in cui si trovano.
    pub folder: String,
    pub rescued: Rescued,
}

/// Volumi di un disco esterno, che non viene modificato. Nessuno se il disco contiene NOVA OS: chi lo usa non si aspetta
/// file che non ha messo lui.
pub fn destinations<D: Disk>(disk: &mut D) -> Result<Vec<Destination>, Error> {
    let sectors = disk.sectors();
    let table: Table =
        nova_partition::read_external(sectors, |sector, data| disk.read(sector, data))?;
    let present = || table.partitions.iter().flatten().copied();
    if present().any(|partition| partition.kind == STATE_PARTITION) {
        return Ok(Vec::new());
    }
    let is_volume = |kind| matches!(kind, LINUX_DATA | WINDOWS_DATA | NTFS_DATA);
    let volumes = present().filter(|partition| is_volume(partition.kind));
    let describe = |partition: Partition| Destination {
        partition,
        space: space(disk, partition),
    };
    Ok(volumes.map(describe).collect())
}

fn space<D: Disk>(disk: &mut D, partition: Partition) -> Option<Space> {
    if partition.kind == NTFS_DATA || disk.is_read_only() {
        return None;
    }
    let mut area = Area::read_only(disk, partition);
    if nova_filesystem::is_present(&mut &mut area).ok()? {
        let files = Ext4FileSystem::mount(&mut area, || 0).ok()?;
        return Some(files.space());
    }
    let files = FatFileSystem::mount(&mut area).ok()?;
    Some(files.space())
}

/// Copia i documenti che si leggono ancora in una cartella nuova di `target`, e li rilegge. Il disco danneggiato non
/// cambia, e non serve averlo riparato prima.
///
/// Finché la copia non è completa la cartella ha un altro nome. `show` riceve i byte copiati di volta in volta. Un errore
/// di `target` è [`nova_ext4_check::Error::Target`].
pub fn save_documents<S: Disk, T: Disk>(
    source: &mut S,
    report: &Report,
    (target, destination): (&mut T, &Destination),
    now: Now,
    show: &mut dyn FnMut(u64),
) -> Result<Saved, Error> {
    if report.is_locked() {
        return Err(Error::Encrypted);
    }
    let mut area = Area::new(target, destination.partition);
    let is_ext4 = nova_filesystem::is_present(&mut &mut area).map_err(refused)?;
    if is_ext4 {
        let mut files = Ext4FileSystem::mount(&mut area, now).map_err(refused)?;
        if files.is_read_only() {
            return Err(refused(FileError::ReadOnly));
        }
        let result = copy(source, report, &mut files, now, show);
        files.unmount().map_err(refused).and(result)
    } else {
        let mut files = FatFileSystem::mount_to_change(&mut area, now).map_err(refused)?;
        if files.is_read_only() {
            return Err(refused(FileError::ReadOnly));
        }
        let result = copy(source, report, &mut files, now, show);
        files.unmount().map_err(refused).and(result)
    }
}

fn refused(error: FileError) -> Error {
    Error::Data(DataError::Target(error))
}

fn copy<S: Disk>(
    source: &mut S,
    report: &Report,
    files: &mut impl FileSystem,
    now: Now,
    show: &mut dyn FnMut(u64),
) -> Result<Saved, Error> {
    let root = files.root();
    let name = free_name(files)?;
    let partial = format!("{name} (incompleto)");
    let partial_name = Name::new(partial.as_bytes()).map_err(refused)?;
    let final_name = Name::new(name.as_bytes()).map_err(refused)?;
    let folder = files.create(root, partial_name, Kind::Directory);
    let folder = folder.map_err(refused)?.node;

    let mut area = Area::read_only(source, report.parts.data);
    let mut data = report.open_data(&mut area)?;
    let rescued = nova_ext4_check::rescue_folder(
        &mut data,
        HOMES.as_bytes(),
        (&mut *files, folder),
        now,
        show,
    )?;
    // La copia prosegue anche dove non riesce a leggere: se il disco non c'è più va detto, invece di elencare tutti i file
    // come danneggiati.
    data.read(0, &mut [0; 4096])?;

    let renamed = files.rename((root, partial_name), (root, final_name));
    renamed.and_then(|_| files.sync()).map_err(refused)?;
    Ok(Saved {
        folder: name,
        rescued,
    })
}

/// Il primo nome che né una copia finita né una interrotta usa già.
fn free_name(files: &mut impl FileSystem) -> Result<String, Error> {
    let root = files.root();
    for number in 1..=MAX_COPIES {
        let name = match number {
            1 => COPY.into(),
            _ => format!("{COPY} {number}"),
        };
        let mut is_free = true;
        for used in [&name, &format!("{name} (incompleto)")] {
            let used = Name::new(used.as_bytes()).map_err(refused)?;
            match files.find(root, used) {
                Ok(_) => is_free = false,
                Err(FileError::NotFound) => {}
                Err(error) => return Err(refused(error)),
            }
        }
        if is_free {
            return Ok(name);
        }
    }
    Err(refused(FileError::Exists))
}

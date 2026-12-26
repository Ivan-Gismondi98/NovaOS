//! Disco dello scenario `file`: una partizione ext4 creata dagli strumenti di Linux, che al termine ne
//! controllano anche il contenuto.

use std::fs::{self, File};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR};

use crate::{Error, disk, image};

const MIB: u64 = 1 << 20;
const DISK: u64 = 72 * MIB;
/// Partizione usata dalla prova.
const VOLUME: std::ops::Range<u64> = MIB..65 * MIB;
/// Partizione vicina, che non deve cambiare.
const NEIGHBOR: std::ops::Range<u64> = 65 * MIB..66 * MIB;
const PATTERN: u8 = 0xa5;

// Gli stessi valori sono in userland/nova-test-program, `files.rs`: vanno cambiati insieme.
const FROM_LINUX: &str = "scritto da Linux\n";
const FROM_NOVA: &str = "scritto da NOVA OS\n";
const LARGE: usize = 3 << 20;

fn large_content() -> Vec<u8> {
    (0..LARGE).map(|index| (index / 7 % 251) as u8).collect()
}

fn volume_path(directory: &Path) -> PathBuf {
    directory.join("volume.img")
}

pub(crate) fn create(directory: &Path) -> Result<(), Error> {
    let content = directory.join("contenuto");
    fs::create_dir_all(content.join("documenti"))?;
    fs::write(content.join("documenti/linux.txt"), FROM_LINUX)?;
    let volume = volume_path(directory);
    File::create(&volume)?.set_len(VOLUME.end - VOLUME.start)?;
    image::execute(
        Command::new("mkfs.ext4")
            .args(["-q", "-F", "-b", "4096", "-d"])
            .arg(&content)
            .arg(&volume),
    )?;

    let disk = File::create(disk::path(directory, 0))?;
    disk.set_len(DISK)?;
    let partitions = [(VOLUME, 1), (NEIGHBOR, 2)].map(|(range, id)| Partition {
        kind: LINUX_DATA,
        id: Guid::new(id),
        first: range.start / SECTOR as u64,
        sectors: (range.end - range.start) / SECTOR as u64,
    });
    let sectors = DISK / SECTOR as u64;
    nova_partition::create(sectors, Guid::new(3), &partitions, |sector, data| {
        disk.write_all_at(data, sector * SECTOR as u64)
    })
    .map_err(|error| format!("tabella delle partizioni non creata: {error:?}"))?;
    disk.write_all_at(&fs::read(&volume)?, VOLUME.start)?;
    let neighbor = vec![PATTERN; (NEIGHBOR.end - NEIGHBOR.start) as usize];
    disk.write_all_at(&neighbor, NEIGHBOR.start)?;
    Ok(())
}

/// Controlla la partizione con gli strumenti di Linux e tutto il resto del disco.
pub(crate) fn check(directory: &Path) -> Result<(), Error> {
    let data = fs::read(disk::path(directory, 0))?;
    let neighbor = &data[NEIGHBOR.start as usize..NEIGHBOR.end as usize];
    if neighbor.iter().any(|byte| *byte != PATTERN) {
        return Err("la partizione vicina è stata modificata".into());
    }
    let volume = volume_path(directory);
    fs::write(&volume, &data[VOLUME.start as usize..VOLUME.end as usize])?;
    image::execute(Command::new("e2fsck").arg("-fn").arg(&volume))?;
    for (path, expected) in [
        ("/documenti/linux.txt", FROM_LINUX.as_bytes()),
        ("/documenti/nova.txt", FROM_NOVA.as_bytes()),
        ("/documenti/grande.bin", &large_content()),
    ] {
        if read_file(&volume, path)? != expected {
            return Err(format!("contenuto inatteso in {path}").into());
        }
    }
    // Eliminato dalla prova.
    if !read_file(&volume, "/temporaneo")?.is_empty() {
        return Err("il file eliminato esiste ancora".into());
    }
    Ok(())
}

/// Contenuto secondo Linux, vuoto se il file non esiste.
fn read_file(volume: &Path, path: &str) -> Result<Vec<u8>, Error> {
    let output = Command::new("debugfs")
        .args(["-R", &format!("cat {path}")])
        .arg(volume)
        .output()
        .map_err(|error| format!("impossibile avviare debugfs: {error}"))?;
    Ok(output.stdout)
}

//! Dischi per le copie automatiche: quello scelto dall'utente e un altro, che non deve cambiare.
//!
//! Il programma che li usa è userland/nova-backup-test, `automatic.rs`: i due file vanno cambiati insieme.

use std::fs::{self, File};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Instant;

use nova_backup::{Archive, Existing, RecoveryKey};

use crate::Error;
use crate::check::{POLL_INTERVAL, wait_for};
use crate::external::{original, path, write_table};
use crate::qmp::{self, Qmp};
use crate::usb::{plug, unplug};
use crate::volume;

/// Dimensioni delle partizioni.
const SIZES: [u64; 2] = [64 << 20, 12 << 20];
/// Primo byte delle partizioni.
const FIRST: u64 = 1 << 20;
pub(crate) const COUNT: u32 = SIZES.len() as u32;
/// Tipo delle partizioni di Linux.
const LINUX: u8 = 0x83;

const CHOSEN: (&str, &str) = ("copie", "usb-storage,drive=esterno0");
/// Collegati all'avvio. Quello delle copie si esamina per ultimo: se il programma stesse ancora esaminando l'altro, non
/// si accorgerebbe che è stato tolto e ricollegato.
pub(crate) const DEVICES: [(&str, &str); 2] = [("altro", "usb-storage,drive=esterno1"), CHOSEN];

pub(crate) fn create(directory: &Path) -> Result<(), Error> {
    let content = directory.join("esterno");
    fs::create_dir_all(&content)?;
    fs::write(content.join("foto.txt"), "di qualcun altro\n")?;
    let volume = directory.join("esterno.img");
    for (index, size) in (0..).zip(SIZES) {
        volume::format(&content, &volume, size)?;
        let disk = path(directory, index);
        let file = File::create(&disk)?;
        file.set_len(FIRST + size)?;
        file.write_all_at(&fs::read(&volume)?, FIRST)?;
        write_table(&disk, LINUX, FIRST, size)?;
        fs::copy(&disk, original(directory, index))?;
    }
    Ok(())
}

pub(crate) fn exchange(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "Disco delle copie da ricollegare", end)?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    unplug(&mut qmp, CHOSEN)?;
    wait_for(log, "Disco delle copie tolto", end)?;
    // QEMU lascia libero il file del disco poco dopo averlo tolto.
    loop {
        match plug(&mut qmp, CHOSEN) {
            Err(_) if Instant::now() < end => thread::sleep(POLL_INTERVAL),
            result => return result,
        }
    }
}

/// Le copie si aprono su Linux con la sola chiave di recupero, e l'altro disco è identico a prima.
pub(crate) fn check(directory: &Path, output: &str) -> Result<(), Error> {
    if fs::read(path(directory, 1))? != fs::read(original(directory, 1))? {
        return Err("è stato modificato un disco senza copie".into());
    }
    let volume = directory.join("copie.img");
    fs::write(&volume, &fs::read(path(directory, 0))?[FIRST as usize..])?;
    volume::check_filesystem(&volume)?;
    let extracted = directory.join("estratti");
    fs::create_dir_all(&extracted)?;
    let status = Command::new("debugfs")
        .args(["-R", &format!("rdump / {}", extracted.display())])
        .arg(&volume)
        .output()
        .map_err(|error| format!("impossibile avviare debugfs: {error}"))?;
    let key = output
        .lines()
        .find_map(|line| line.split_once("Chiave di recupero "));
    let key = key.and_then(|(_, key)| RecoveryKey::parse(key.trim()));
    let key = key.ok_or("chiave di recupero assente")?;
    let mut archive = Archive::open(&extracted.join("Copie NOVA OS"), &key)
        .map_err(|error| format!("{error}: {}", String::from_utf8_lossy(&status.stderr)))?;
    let copies = archive.copies()?;
    let [copy] = copies.as_slice() else {
        return Err(format!("copie inattese: {copies:?}").into());
    };
    let found = archive.check()?;
    if !(found.copies.is_empty() && found.files.is_empty()) {
        return Err(format!("copia alterata: {found:?}").into());
    }
    let target = directory.join("ripristinati");
    archive.restore(copy.id, None, &target, Existing::Keep)?;
    if fs::read(target.join("dati/documenti/lettera.txt"))? != b"nuova\n" {
        return Err("contenuto inatteso nella copia".into());
    }
    if fs::read(extracted.join("foto.txt"))? != b"di qualcun altro\n" {
        return Err("i file che erano sul disco delle copie sono cambiati".into());
    }
    Ok(())
}

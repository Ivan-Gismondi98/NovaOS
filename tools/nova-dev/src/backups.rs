//! Dischi per le copie automatiche: quello scelto dall'utente e un altro, che non deve cambiare.
//!
//! Il programma che li usa è userland/nova-backup-test, `automatic.rs`: i due file vanno cambiati insieme.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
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

/// Dimensioni delle partizioni. La prima è quella di un vero disco per le copie: da 128 GiB in su il registro delle
/// modifiche di Linux è lungo 1 GiB, e per aprirlo il servizio dei file ha poca memoria.
const SIZES: [u64; 2] = [140 << 30, 12 << 20];
/// Primo byte delle partizioni.
const FIRST: u64 = 1 << 20;
pub(crate) const COUNT: u32 = SIZES.len() as u32;
/// Tipo delle partizioni di Linux.
const LINUX: u8 = 0x83;

const CHOSEN: (&str, &str) = ("copie", "usb-storage,drive=esterno0");
/// Collegati all'avvio. Quello delle copie si esamina per primo: il programma può stare ancora esaminando l'altro
/// quando viene tolto e ricollegato.
pub(crate) const DEVICES: [(&str, &str); 2] = [CHOSEN, ("altro", "usb-storage,drive=esterno1")];

pub(crate) fn create(directory: &Path) -> Result<(), Error> {
    let content = directory.join("esterno");
    fs::create_dir_all(&content)?;
    fs::write(content.join("foto.txt"), "di qualcun altro\n")?;
    for (index, size) in (0..).zip(SIZES) {
        let disk = path(directory, index);
        // I file occupano solo ciò che contengono.
        File::create(&disk)?.set_len(FIRST + size)?;
        volume::format_part(&content, &disk, FIRST, size)?;
        write_table(&disk, LINUX, FIRST, size)?;
    }
    fs::copy(path(directory, 1), original(directory, 1))?;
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

/// Il disco scelto nelle Impostazioni contiene un archivio, e ciò che c'era prima.
pub(crate) fn check_chosen(directory: &Path) -> Result<(), Error> {
    let extracted = extract(directory)?;
    if !extracted.join("Copie NOVA OS").is_dir() {
        return Err("sul disco scelto non ci sono copie".into());
    }
    check_others(&extracted)
}

fn check_others(extracted: &Path) -> Result<(), Error> {
    if fs::read(extracted.join("foto.txt"))? != b"di qualcun altro\n" {
        return Err("i file che erano sul disco delle copie sono cambiati".into());
    }
    Ok(())
}

/// I file del disco delle copie.
fn extract(directory: &Path) -> Result<PathBuf, Error> {
    let mut volume = path(directory, 0).into_os_string();
    volume.push(format!("?offset={FIRST}"));
    let volume = PathBuf::from(volume);
    volume::check_filesystem(&volume)?;
    let extracted = directory.join("estratti");
    fs::create_dir_all(&extracted)?;
    Command::new("debugfs")
        .args(["-R", &format!("rdump / {}", extracted.display())])
        .arg(&volume)
        .output()
        .map_err(|error| format!("impossibile avviare debugfs: {error}"))?;
    Ok(extracted)
}

/// Le copie si aprono su Linux con la sola chiave di recupero, e l'altro disco è identico a prima.
pub(crate) fn check(directory: &Path, output: &str) -> Result<(), Error> {
    if fs::read(path(directory, 1))? != fs::read(original(directory, 1))? {
        return Err("è stato modificato un disco senza copie".into());
    }
    let extracted = extract(directory)?;
    let key = output
        .lines()
        .find_map(|line| line.split_once("Chiave di recupero "));
    let key = key.and_then(|(_, key)| RecoveryKey::parse(key.trim()));
    let key = key.ok_or("chiave di recupero assente")?;
    let mut archive = Archive::open(&extracted.join("Copie NOVA OS"), &key)?;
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
    check_others(&extracted)
}

//! Disco degli scenari che usano i file: una partizione ext4 creata dagli strumenti di Linux, che al
//! termine ne controllano anche il contenuto.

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
/// Identificatore della partizione, nella forma scritta tra i parametri di avvio.
pub(crate) const SYSTEM: &str = "00000000-0000-0000-0000-000000000001";
const PATTERN: u8 = 0xa5;

// Gli stessi valori sono in userland/nova-test-program, `files.rs`: vanno cambiati insieme.
const FROM_LINUX: &str = "scritto da Linux\n";
const FROM_NOVA: &str = "scritto da NOVA OS\n";
const LARGE: usize = 3 << 20;
/// Lo scrive userland/nova-std-test, `files.rs`.
const FROM_STD: &str = "scritto con la libreria standard\n";

fn large_content() -> Vec<u8> {
    (0..LARGE).map(|index| (index / 7 % 251) as u8).collect()
}

fn content_path(directory: &Path) -> PathBuf {
    directory.join("contenuto")
}

fn volume_path(directory: &Path) -> PathBuf {
    directory.join("volume.img")
}

/// `programs` indica nome e file dei programmi da aggiungere.
pub(crate) fn create(directory: &Path, programs: &[(&str, PathBuf)]) -> Result<(), Error> {
    let content = content_path(directory);
    for folder in ["documenti", "dati", "programmi"] {
        fs::create_dir_all(content.join(folder))?;
    }
    for (name, program) in programs {
        fs::copy(program, content.join("programmi").join(name))?;
    }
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

/// Come [`create`], con i servizi dichiarati nel repository e altri quattro che il sistema deve escludere.
pub(crate) fn create_system(directory: &Path, programs: &[(&str, PathBuf)]) -> Result<(), Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let content = content_path(directory);
    fs::create_dir_all(content.join("registro"))?;
    let declaration = fs::read_to_string(root.join("services/nova-audit/servizio.txt"))?;
    let program = root.join("target/x86_64-unknown-none/debug/nova-audit");
    for (name, declaration) in [
        ("registro", declaration.as_str()),
        ("errato", "pagine = molte\n"),
        ("orfano", "pagine = 100\ndipendenze = assente\n"),
        ("enorme", "pagine = 100000000\n"),
        ("vuoto", "pagine = 100\n"),
    ] {
        let service = content.join("servizi").join(name);
        fs::create_dir_all(&service)?;
        fs::write(service.join("servizio.txt"), declaration)?;
    }
    fs::copy(program, content.join("servizi/registro/programma"))?;
    create(directory, programs)
}

/// Controlla la partizione con gli strumenti di Linux e tutto il resto del disco.
pub(crate) fn check(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (path, expected) in [
        ("/documenti/linux.txt", FROM_LINUX.as_bytes()),
        ("/documenti/nova.txt", FROM_NOVA.as_bytes()),
        ("/documenti/grande.bin", &large_content()),
    ] {
        expect_file(&volume, path, expected)?;
    }
    // Eliminato dalla prova.
    expect_file(&volume, "/temporaneo", b"")
}

/// Come [`check`], per i file scritti tramite il gestore dei volumi.
pub(crate) fn check_managed(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    for (path, expected) in [
        ("/documenti/linux.txt", FROM_LINUX),
        ("/documenti/nova.txt", FROM_NOVA),
        ("/documenti/ultimo.txt", FROM_NOVA),
        ("/documenti/prova", ""),
    ] {
        expect_file(&volume, path, expected.as_bytes())?;
    }
    Ok(())
}

/// Come [`check`], per i file dei programmi.
pub(crate) fn check_programs(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    expect_file(&volume, "/dati/std.txt", FROM_STD.as_bytes())?;
    // Creati da programmi che non ne avevano il diritto, oppure eliminati.
    for path in [
        "/programmi/nuovo",
        "/segreto",
        "/dati/segreto",
        "/dati/lavoro",
    ] {
        expect_file(&volume, path, b"")?;
    }
    Ok(())
}

/// Come [`check`], per il contatore scritto da userland/nova-session e il registro delle operazioni:
/// ogni avvio può essere stato interrotto prima di aggiornarli, tranne l'ultimo.
pub(crate) fn check_system(directory: &Path) -> Result<(), Error> {
    let volume = extract(directory)?;
    let count = String::from_utf8(read_file(&volume, "/dati/avvii.txt")?)?;
    match count.trim().parse() {
        Ok(1..=5) => {}
        _ => return Err(format!("avvii contati: {count:?}").into()),
    }
    let log = String::from_utf8(read_file(&volume, "/registro/operazioni.txt")?)?;
    check_log(&log).map_err(|error| format!("{error} nel registro delle operazioni:\n{log}").into())
}

fn check_log(log: &str) -> Result<(), &'static str> {
    let lines: Vec<Vec<&str>> = log.lines().map(|line| line.split(' ').collect()).collect();
    for (index, line) in lines.iter().enumerate() {
        let [number, date, origin, _, _, _] = line[..] else {
            return Err("riga errata");
        };
        if number != (index + 1).to_string() || origin != "NOVA" {
            return Err("numero o origine errati");
        }
        if date.len() != "2026-12-26T01:02:03Z".len() {
            return Err("data errata");
        }
    }
    // Ciò che è avvenuto dopo l'ultima interruzione.
    let last: Vec<String> = lines[lines.len().saturating_sub(7)..]
        .iter()
        .map(|line| line[3..].join(" "))
        .collect();
    let expected = [
        "servizio-escluso errato fallita",
        "servizio-escluso enorme fallita",
        "servizio-escluso orfano fallita",
        "servizio-escluso vuoto fallita",
        "sistema-ripartito sistema riuscita",
        "sessione-avviata sessione riuscita",
        "sessione-terminata sessione riuscita",
    ];
    if last != expected {
        return Err("operazioni inattese");
    }
    Ok(())
}

/// Copia la partizione in un file, dopo aver controllato tutto il resto del disco.
fn extract(directory: &Path) -> Result<PathBuf, Error> {
    let data = fs::read(disk::path(directory, 0))?;
    let neighbor = &data[NEIGHBOR.start as usize..NEIGHBOR.end as usize];
    if neighbor.iter().any(|byte| *byte != PATTERN) {
        return Err("la partizione vicina è stata modificata".into());
    }
    let volume = volume_path(directory);
    fs::write(&volume, &data[VOLUME.start as usize..VOLUME.end as usize])?;
    image::execute(Command::new("e2fsck").arg("-fn").arg(&volume))?;
    Ok(volume)
}

/// Un file atteso vuoto può anche non esistere.
fn expect_file(volume: &Path, path: &str, expected: &[u8]) -> Result<(), Error> {
    if read_file(volume, path)? != expected {
        return Err(format!("contenuto inatteso in {path}").into());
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

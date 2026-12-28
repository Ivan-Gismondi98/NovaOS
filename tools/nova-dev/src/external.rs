//! Dischi esterni preparati da altri: creazione, collegamento e controllo che NOVA OS non li abbia modificati.
//!
//! Gli stessi file sono attesi da userland/nova-test-program, `external.rs`: vanno cambiati insieme.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use nova_exfat_image::{Blocks, Item, Options};
use nova_fat::FatFileSystem;
use nova_vfs::{Disk, DiskError, FileSystem, Info, Name};

use crate::Error;
use crate::check::wait_for;
use crate::image::mtools;
use crate::qmp::{self, Qmp};
use crate::usb::{plug, unplug};
use crate::volume::DOCUMENTS;

const SECTOR: usize = 512;
/// Una partizione FAT16 in una tabella nel formato precedente, un disco illeggibile, uno senza partizioni, una
/// partizione exFAT e una NTFS.
pub(crate) const COUNT: u32 = 5;
const SIZE: u64 = 16 << 20;
/// Primo settore della partizione.
const FIRST: u32 = 2048;
/// Primo settore del terzo volume nel disco diviso: ognuno occupa 16 MiB, e il secondo viene eliminato.
const THIRD: u32 = FIRST + 2 * 32_768;
const LARGE: usize = 1_000_003;
const TEXT: &str = "scritto da un altro sistema\n";

/// Dispositivo presente all'avvio.
pub(crate) const DEVICES: [(&str, &str); 1] = [("primo", "usb-storage,drive=esterno0")];

/// Il disco illeggibile, da 64 MiB.
pub(crate) const UNREADABLE: (&str, &str) = ("secondo", "usb-storage,drive=esterno1");

pub(crate) fn path(directory: &Path, index: u32) -> PathBuf {
    directory.join(format!("esterno{index}.img"))
}

pub(crate) fn original(directory: &Path, index: u32) -> PathBuf {
    path(directory, index).with_extension("originale")
}

pub(crate) fn create(directory: &Path) -> Result<(), Error> {
    let large: Vec<u8> = (0..LARGE).map(|index| (index / 7 % 251) as u8).collect();
    let source = directory.join("grande");
    fs::write(&source, &large)?;
    let text = directory.join("testo");
    fs::write(&text, TEXT)?;
    for index in 0..COUNT {
        // Quello illeggibile viene poi preparato in ext4, che ha bisogno di più spazio.
        let size = if index == 1 { 4 * SIZE } else { SIZE };
        File::create(path(directory, index))?.set_len(size)?;
    }

    let first = path(directory, 0);
    let length = (SIZE / SECTOR as u64) as u32 - FIRST;
    let mut record = table(6, FIRST, length);
    write_start(&first, &record)?;
    let mut partition = first.into_os_string();
    partition.push(format!("@@{}", u64::from(FIRST) * SECTOR as u64));
    let partition = Path::new(&partition);
    format(partition, length, &["-v", "LE MIE FOTO"])?;
    mtools("mmd", partition, ["::/Vacanze al mare"])?;
    copy(partition, &text, "::/Relazione finale.txt")?;
    copy(partition, &source, "::/Vacanze al mare/foto.raw")?;

    // Una tabella con una partizione fuori dal disco.
    record[454..458].copy_from_slice(&u32::MAX.to_le_bytes());
    write_start(&path(directory, 1), &record)?;

    let last = path(directory, 2);
    format(&last, (SIZE / SECTOR as u64) as u32, &[])?;
    copy(&last, &text, "::/unico.txt")?;

    let items = [
        Item::file("Relazione finale.txt", Blocks::Adjacent, TEXT.as_bytes()),
        Item::directory(
            "Vacanze al mare",
            Blocks::Scattered,
            vec![
                Item::file("foto.raw", Blocks::Adjacent, &large),
                Item::file("copia.raw", Blocks::Scattered, &large),
            ],
        ),
    ];
    let options = Options {
        length: length as usize * SECTOR,
        sector: SECTOR,
        cluster: 4096,
        serial: 0x1234_5678,
    };
    let mut disk = vec![0; FIRST as usize * SECTOR];
    disk[..SECTOR].copy_from_slice(&table(7, FIRST, length));
    let volume = nova_exfat_image::build(options, &items);
    disk.extend(volume.ok_or("il volume exFAT non basta")?);
    fs::write(path(directory, 3), &disk)?;

    let volume = nova_ntfs_image::build().ok_or("il volume NTFS non è valido")?;
    disk.truncate(FIRST as usize * SECTOR);
    // Due dischi con lo stesso numero non si possono usare insieme.
    disk[440] ^= 1;
    disk.extend(volume);
    fs::write(path(directory, 4), disk)?;
    for index in 0..COUNT {
        fs::copy(path(directory, index), original(directory, index))?;
    }
    Ok(())
}

/// Tabella nel formato precedente a GPT, con una partizione.
fn table(kind: u8, first: u32, sectors: u32) -> [u8; SECTOR] {
    let mut record = [0; SECTOR];
    record[440..444].copy_from_slice(&0x1234_5678_u32.to_le_bytes());
    record[446 + 4] = kind;
    record[454..458].copy_from_slice(&first.to_le_bytes());
    record[458..462].copy_from_slice(&sectors.to_le_bytes());
    record[510..].copy_from_slice(&[0x55, 0xaa]);
    record
}

/// Una chiavetta FAT con un nome e un file, in una partizione da `size` byte.
pub(crate) fn create_stick(
    directory: &Path,
    index: u32,
    (name, size): (&str, u64),
    (file, text): (&str, &str),
) -> Result<(), Error> {
    let disk = path(directory, index);
    let first = u64::from(FIRST) * SECTOR as u64;
    File::create(&disk)?.set_len(first + size)?;
    write_table(&disk, 6, first, size)?;
    let source = directory.join("nota");
    fs::write(&source, text)?;
    let mut partition = disk.into_os_string();
    partition.push(format!("@@{first}"));
    let partition = Path::new(&partition);
    format(partition, (size / SECTOR as u64) as u32, &["-v", name])?;
    copy(partition, &source, &format!("::/{file}"))
}

/// Aggiunge a un disco una tabella con una sola partizione. Posizione e lunghezza sono in byte.
pub(crate) fn write_table(path: &Path, kind: u8, first: u64, length: u64) -> Result<(), Error> {
    let [first, length] = [first, length].map(|bytes| (bytes / SECTOR as u64) as u32);
    write_start(path, &table(kind, first, length))
}

fn write_start(path: &Path, data: &[u8]) -> Result<(), Error> {
    use std::io::Write;
    File::options().write(true).open(path)?.write_all(data)?;
    Ok(())
}

fn format(image: &Path, sectors: u32, options: &[&str]) -> Result<(), Error> {
    let sectors = sectors.to_string();
    let size = ["-T", &sectors, "-h", "64", "-s", "32", "-c", "4"];
    let arguments = size.iter().chain(options).chain(&["::"]);
    mtools("mformat", image, arguments)
}

fn copy(image: &Path, source: &Path, destination: &str) -> Result<(), Error> {
    mtools(
        "mcopy",
        image,
        [source.as_os_str(), OsStr::new(destination)],
    )
}

pub(crate) fn exchange(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "Disco esterno da togliere", end)?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    unplug(&mut qmp, DEVICES[0])?;
    wait_for(log, "Disco esterno tolto", end)?;
    plug_large(&mut qmp)?;
    wait_for(log, "Disco esterno 0 non leggibile", end)?;
    plug(&mut qmp, ("terzo", "usb-storage,drive=esterno2"))?;
    wait_for(log, "Disco 1: 1 partizioni", end)?;
    plug(&mut qmp, ("quarto", "usb-storage,drive=esterno3"))?;
    wait_for(log, "Disco 2: 1 partizioni", end)?;
    plug(&mut qmp, ("quinto", "usb-storage,drive=esterno4"))?;
    wait_for(log, "Disco da togliere durante una scrittura", end)?;
    // Il programma continua a scrivere finché ci riesce.
    std::thread::sleep(Duration::from_millis(300));
    unplug(&mut qmp, (LARGE_DISK, ""))?;
    wait_for(log, "Disco tolto durante una scrittura", end)?;
    // QEMU libera il disco poco dopo averlo tolto.
    while let Err(error) = plug_large(&mut qmp) {
        if Instant::now() > end {
            return Err(error);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

const LARGE_DISK: &str = "secondo";

/// Collega il disco illeggibile, che ha settori da 4096 byte. `usb-storage` non li prevede: serve un dispositivo USB a
/// cui si aggiunge il disco, prima di mostrarlo al sistema.
fn plug_large(qmp: &mut Qmp) -> Result<(), Error> {
    plug(qmp, (LARGE_DISK, "usb-bot"))?;
    let disk = qmp.ask(&format!(
        r#"{{"execute":"device_add","arguments":{{"driver":"scsi-hd","id":"unita","bus":"{LARGE_DISK}.0","drive":"esterno1","logical_block_size":4096,"physical_block_size":4096}}}}"#
    ));
    if let Err(error) = disk {
        // Il disco può essere ancora di quello tolto: chi chiama riprova.
        unplug(qmp, (LARGE_DISK, ""))?;
        return Err(error.into());
    }
    qmp.ask(&format!(
        r#"{{"execute":"qom-set","arguments":{{"path":"/machine/peripheral/{LARGE_DISK}","property":"attached","value":true}}}}"#
    ))?;
    Ok(())
}

/// Collega il disco illeggibile e poi l'altro, attendendo il suono di ciascuno.
pub(crate) fn plug_others(qmp: &mut Qmp, log: &Path, end: Instant) -> Result<(), Error> {
    // Prima di questo tempo un disco conta come già presente all'avvio, e non suona: vedere `DISCOVERY` in
    // services/nova-system, `external.rs`.
    std::thread::sleep(Duration::from_secs(5));
    plug(qmp, UNREADABLE)?;
    wait_for(log, "Suono dispositivi.non-riconosciuto: ", end)?;
    plug(qmp, ("terzo", "usb-storage,drive=esterno2"))?;
    wait_for(log, "Suono dispositivi.usb-collegato: ", end)
}

/// I dischi degli altri non cambiano mai.
pub(crate) fn check(directory: &Path) -> Result<(), Error> {
    check_same(directory, 0..COUNT)
}

/// La copia sul primo disco è stata interrotta togliendo la sua autorizzazione: i file di prima ci sono ancora.
pub(crate) fn check_interrupted(directory: &Path) -> Result<(), Error> {
    const PART: usize = 64 << 10;
    // La seconda volta il disco è stato fermato senza chiuderlo: gli errori sono ammessi, ma non nei file di prima.
    let volume = fs::read(path(directory, 0))?.split_off(FIRST as usize * SECTOR);
    let mut volume = FatFileSystem::mount(Image(volume)).map_err(debug)?;
    let large = fs::read(directory.join("grande"))?;
    for (path, expected) in [
        ("Relazione finale.txt", TEXT.as_bytes()),
        ("Vacanze al mare/foto.raw", &large),
    ] {
        if read(&mut volume, path)? != expected {
            return Err(format!("disco revocato: {path} è diverso").into());
        }
    }
    let copy = read(&mut volume, "copia.bin")?;
    let mut parts = (1..).zip(copy.chunks(PART));
    if !parts.all(|(number, part)| part.iter().all(|byte| *byte == number)) {
        return Err("disco revocato: la copia contiene altri dati".into());
    }
    Ok(())
}

/// RustyFiles ha modificato il primo disco e preparato il secondo.
pub(crate) fn check_files(directory: &Path) -> Result<(), Error> {
    check_same(directory, 2..COUNT)?;
    let mut prepared = check_volume(directory, 1, FIRST, "fsck.exfat")?;
    find(&mut prepared, "copie")?;
    let mut volume = check_volume(directory, 0, FIRST, "fsck.fat")?;
    let large = fs::read(directory.join("grande"))?;
    for (path, expected) in [
        ("lettera.txt", DOCUMENTS[4].1.as_bytes()),
        ("Vacanze al mare/foto.raw", &large),
    ] {
        if read(&mut volume, path)? != expected {
            return Err(format!("chiavetta: {path} è diverso").into());
        }
    }
    find(&mut volume, "da portare")?;
    if find(&mut volume, "Relazione finale.txt").is_ok() {
        return Err("chiavetta: file non eliminato".into());
    }
    Ok(())
}

/// Dischi modificati dalla prova, con il primo settore del filesystem.
const CHANGED: [(u32, u32, Option<&str>, &str); 4] = [
    // Cancellato e diviso dalla prova.
    (1, FIRST, None, "fsck.exfat"),
    (1, THIRD, None, "fsck.exfat"),
    (2, 0, Some("unico.txt"), "fsck.fat"),
    (3, FIRST, Some("Relazione finale.txt"), "fsck.exfat"),
];

/// I dischi modificati contengono ciò che c'era prima e ciò che è stato aggiunto, gli altri non cambiano.
pub(crate) fn check_changed(directory: &Path) -> Result<(), Error> {
    let is_changed = |index: &u32| CHANGED.iter().any(|(changed, ..)| changed == index);
    check_same(directory, (0..COUNT).filter(|index| !is_changed(index)))?;
    check_table(directory)?;
    for (index, first, old, program) in CHANGED {
        let mut files = check_volume(directory, index, first, program)?;
        // Il volume conta nei settori del disco, che in quello preparato dalla prova sono da 4096 byte.
        let shift = fs::read(directory.join("volume"))?[108];
        if old.is_none() && shift != 12 {
            return Err(format!("disco esterno {index}: settori da 2^{shift} byte").into());
        }
        let new = [
            "Creata da NOVA OS/prova.txt",
            "Creata da NOVA OS/Perché no.txt",
        ];
        for path in old.into_iter().chain(new) {
            if read(&mut files, path)? != TEXT.as_bytes() {
                return Err(format!("disco esterno {index}: {path} è diverso").into());
            }
        }
        if find(&mut files, "Da eliminare").is_ok() {
            return Err(format!("disco esterno {index}: file non eliminato").into());
        }
    }
    Ok(())
}

/// Entrambe le copie della tabella del disco diviso descrivono i due volumi rimasti.
fn check_table(directory: &Path) -> Result<(), Error> {
    let mut data = fs::read(path(directory, 1))?;
    let size = nova_partition::Size {
        sectors: (data.len() / SECTOR) as u64,
        block: 8,
    };
    for from_backup in [false, true] {
        let table = nova_partition::read(size, |sector, target| {
            let start = sector as usize * SECTOR;
            target.copy_from_slice(&data[start..start + SECTOR]);
            Ok::<_, std::convert::Infallible>(())
        });
        let table = table.map_err(|error| format!("tabella del disco diviso: {error:?}"))?;
        let partitions = table.partitions.iter().flatten();
        let first = partitions.map(|partition| partition.first);
        if table.from_backup != from_backup || !first.eq([FIRST, THIRD].map(u64::from)) {
            return Err("il disco diviso ha una tabella inattesa".into());
        }
        // Un errore nella prima copia, per leggere la seconda.
        data[8 * SECTOR + 57] ^= 1;
    }
    Ok(())
}

/// Apre il volume di un disco, copiato in `volume`, dopo averlo fatto controllare dallo strumento di Linux.
pub(crate) fn check_volume(
    directory: &Path,
    index: u32,
    first: u32,
    program: &str,
) -> Result<FatFileSystem<Image>, Error> {
    let volume = fs::read(path(directory, index))?.split_off(first as usize * SECTOR);
    let file = directory.join("volume");
    fs::write(&file, &volume)?;
    // Se è installato, non deve trovare nulla da correggere.
    match Command::new(program).arg("-n").arg(&file).output() {
        Ok(output) if !output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout);
            return Err(format!("disco esterno {index}: {text}").into());
        }
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    FatFileSystem::mount(Image(volume)).map_err(debug)
}

fn read(files: &mut FatFileSystem<Image>, path: &str) -> Result<Vec<u8>, Error> {
    let info = find(files, path)?;
    let mut data = vec![0; info.length as usize];
    files.read(info.node, 0, &mut data).map_err(debug)?;
    Ok(data)
}

pub(crate) struct Image(Vec<u8>);

impl Disk for Image {
    fn sectors(&self) -> u64 {
        (self.0.len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        true
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let start = sector as usize * SECTOR;
        let source = self.0.get(start..start + target.len());
        target.copy_from_slice(source.ok_or(DiskError)?);
        Ok(())
    }

    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), DiskError> {
        Err(DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

fn find(files: &mut impl FileSystem, path: &str) -> Result<Info, Error> {
    let mut info = files.info(files.root()).map_err(debug)?;
    for name in path.split('/') {
        let name = Name::new(name.as_bytes()).map_err(debug)?;
        let found = files.find(info.node, name);
        info = found.map_err(|error| format!("{path}: {error:?}"))?;
    }
    Ok(info)
}

fn debug(error: nova_vfs::Error) -> Error {
    format!("filesystem: {error:?}").into()
}

fn check_same(directory: &Path, disks: impl Iterator<Item = u32>) -> Result<(), Error> {
    for index in disks {
        if fs::read(path(directory, index))? != fs::read(original(directory, index))? {
            return Err(format!("il disco esterno {index} è stato modificato").into());
        }
    }
    Ok(())
}

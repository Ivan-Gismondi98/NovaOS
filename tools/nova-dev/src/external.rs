//! Dischi esterni preparati da altri: creazione, collegamento e controllo che NOVA OS non li abbia modificati.
//!
//! Gli stessi file sono attesi da userland/nova-test-program, `external.rs`: vanno cambiati insieme.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nova_exfat_image::{Blocks, Item, Options};

use crate::Error;
use crate::check::wait_for;
use crate::image::mtools;
use crate::qmp::{self, Qmp};
use crate::usb::{plug, unplug};

const SECTOR: usize = 512;
/// Una partizione FAT16 in una tabella nel formato precedente, un disco illeggibile, uno senza partizioni, una
/// partizione exFAT e una NTFS.
pub(crate) const COUNT: u32 = 5;
const SIZE: u64 = 16 << 20;
/// Primo settore della partizione.
const FIRST: u32 = 2048;
const LARGE: usize = 1_000_003;
const TEXT: &str = "scritto da un altro sistema\n";

/// Dispositivo presente all'avvio.
pub(crate) const DEVICES: [(&str, &str); 1] = [("primo", "usb-storage,drive=esterno0")];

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
        File::create(path(directory, index))?.set_len(SIZE)?;
    }

    let first = path(directory, 0);
    let length = (SIZE / SECTOR as u64) as u32 - FIRST;
    let mut record = table(6, FIRST, length);
    write_start(&first, &record)?;
    let mut partition = first.into_os_string();
    partition.push(format!("@@{}", u64::from(FIRST) * SECTOR as u64));
    let partition = Path::new(&partition);
    format(partition, length)?;
    mtools("mmd", partition, ["::/Vacanze al mare"])?;
    copy(partition, &text, "::/Relazione finale.txt")?;
    copy(partition, &source, "::/Vacanze al mare/foto.raw")?;

    // Una tabella con una partizione fuori dal disco.
    record[454..458].copy_from_slice(&u32::MAX.to_le_bytes());
    write_start(&path(directory, 1), &record)?;

    let last = path(directory, 2);
    format(&last, (SIZE / SECTOR as u64) as u32)?;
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

fn format(image: &Path, sectors: u32) -> Result<(), Error> {
    let sectors = sectors.to_string();
    mtools(
        "mformat",
        image,
        ["-T", &sectors, "-h", "64", "-s", "32", "-c", "4", "::"],
    )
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
    plug(&mut qmp, ("secondo", "usb-storage,drive=esterno1"))?;
    wait_for(log, "Disco esterno 0 non leggibile", end)?;
    plug(&mut qmp, ("terzo", "usb-storage,drive=esterno2"))?;
    wait_for(log, "Disco 1: 1 partizioni", end)?;
    plug(&mut qmp, ("quarto", "usb-storage,drive=esterno3"))?;
    wait_for(log, "Disco 2: 1 partizioni", end)?;
    plug(&mut qmp, ("quinto", "usb-storage,drive=esterno4"))
}

/// Collega il disco illeggibile e poi l'altro, attendendo il suono di ciascuno.
pub(crate) fn plug_others(qmp: &mut Qmp, log: &Path, end: Instant) -> Result<(), Error> {
    // Prima di questo tempo un disco conta come già presente all'avvio, e non suona: vedere `DISCOVERY` in
    // services/nova-system, `external.rs`.
    std::thread::sleep(Duration::from_secs(5));
    plug(qmp, ("secondo", "usb-storage,drive=esterno1"))?;
    wait_for(log, "Suono dispositivi.non-riconosciuto: ", end)?;
    plug(qmp, ("terzo", "usb-storage,drive=esterno2"))?;
    wait_for(log, "Suono dispositivi.usb-collegato: ", end)
}

/// I dischi degli altri non cambiano mai.
pub(crate) fn check(directory: &Path) -> Result<(), Error> {
    for index in 0..COUNT {
        if fs::read(path(directory, index))? != fs::read(original(directory, index))? {
            return Err(format!("il disco esterno {index} è stato modificato").into());
        }
    }
    Ok(())
}

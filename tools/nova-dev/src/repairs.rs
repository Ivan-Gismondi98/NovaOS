//! Dischi per la riparazione: uno danneggiato, uno su cui copiare e uno troppo piccolo.
//!
//! Il programma che li usa è `userland/nova-disk-repair-test`: i due file vanno cambiati insieme.

use std::fs::{self, File};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Instant;

use crate::check::{POLL_INTERVAL, wait_for};
use crate::external::{path, write_table};
use crate::qmp::{self, Qmp};
use crate::usb::{plug, unplug};
use crate::{Error, image, volume};

/// Dimensioni delle partizioni.
const SIZES: [u64; 3] = [64 << 20, 48 << 20, 8 << 20];
/// Primo byte delle partizioni.
const FIRST: u64 = 1 << 20;
pub(crate) const COUNT: u32 = SIZES.len() as u32;
/// Tipo delle partizioni di Linux.
const LINUX: u8 = 0x83;

const DAMAGED: (&str, &str) = ("danneggiato", "usb-storage,drive=esterno0");
const OUTSIDE: (&str, &str) = ("esterno", "usb-storage,drive=esterno1");
pub(crate) const DEVICES: [(&str, &str); 3] =
    [DAMAGED, OUTSIDE, ("piccolo", "usb-storage,drive=esterno2")];

/// Nomi dei volumi. Li conosce anche `graphics/nova-desktop-test`, `examples/scrivania/disks.rs`.
const NAMES: [&str; 3] = ["FOTO", "COPIE", "PICCOLO"];

/// File intatti e file danneggiati.
const WHOLE: usize = 12;
const LOST: usize = 3;
const LENGTH: usize = 1_500_000;
const SMALL: &str = "zucca.txt";

fn content(index: usize) -> Vec<u8> {
    (0..LENGTH)
        .map(|place| ((place / 5 + index * 31) % 251) as u8 + 1)
        .collect()
}

pub(crate) fn create(directory: &Path) -> Result<(), Error> {
    let source = directory.join("danneggiato");
    fs::create_dir_all(source.join("lavoro"))?;
    for index in 0..WHOLE {
        fs::write(source.join(format!("foto {index}.raw")), content(index))?;
    }
    for index in 0..LOST {
        fs::write(source.join(format!("lavoro/perso {index}.txt")), "perso\n")?;
    }
    fs::write(source.join(SMALL), "ci sta ovunque\n")?;
    let others = directory.join("altri");
    fs::create_dir_all(&others)?;
    fs::write(others.join("nota.txt"), "di qualcun altro\n")?;

    let volume = directory.join("esterno.img");
    for (index, size) in (0..).zip(SIZES) {
        let source = if index == 0 { &source } else { &others };
        volume::format(source, &volume, size)?;
        let request = format!("ssv volume_name {}", NAMES[index as usize]);
        debugfs(&["-w", "-R", &request], &volume)?;
        if index == 0 {
            for lost in 0..LOST {
                // Il contenuto non si trova più.
                let request = format!("sif \"/lavoro/perso {lost}.txt\" block[0] 0");
                debugfs(&["-w", "-R", &request], &volume)?;
            }
            // Un errore che si corregge senza perdere nulla.
            debugfs(&["-w", "-R", "ssv free_blocks_count 5"], &volume)?;
        }
        let disk = path(directory, index);
        let file = File::create(&disk)?;
        file.set_len(FIRST + size)?;
        file.write_all_at(&fs::read(&volume)?, FIRST)?;
        write_table(&disk, LINUX, FIRST, size)?;
    }
    Ok(())
}

fn debugfs(arguments: &[&str], volume: &Path) -> Result<(), Error> {
    image::execute(Command::new("debugfs").args(arguments).arg(volume))
}

/// Toglie i dischi durante i lavori, e poi li ricollega.
pub(crate) fn exchange(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let control = qmp::path(directory);
    let mut qmp = None;
    for (name, device) in [
        ("su cui copiare", OUTSIDE),
        ("danneggiato", DAMAGED),
        ("in eliminazione", DAMAGED),
    ] {
        wait_for(log, &format!("Disco {name} da togliere"), end)?;
        let qmp = match &mut qmp {
            Some(qmp) => qmp,
            None => qmp.insert(Qmp::connect(&control)?),
        };
        unplug(qmp, device)?;
        wait_for(log, &format!("Disco {name} tolto"), end)?;
        // QEMU lascia libero il file del disco poco dopo averlo tolto.
        while let Err(error) = plug(qmp, device) {
            if Instant::now() > end {
                return Err(error);
            }
            thread::sleep(POLL_INTERVAL);
        }
    }
    Ok(())
}

/// Per Linux il disco riparato è sano e ha tutti gli altri file, che sono anche nel recupero.
pub(crate) fn check(directory: &Path, output: &str) -> Result<(), Error> {
    let folder = output
        .lines()
        .find_map(|line| line.split_once("Recuperati in: "));
    let folder = folder.ok_or("cartella del recupero assente")?.1.trim();
    let volume = directory.join("controllo.img");
    let places = [
        (0, String::new()),
        (1, format!("{folder}/File/")),
        (2, "Recupero 1/File/".into()),
    ];
    for (index, prefix) in places {
        fs::write(
            &volume,
            &fs::read(path(directory, index))?[FIRST as usize..],
        )?;
        volume::check_filesystem(&volume)?;
        let extracted = directory.join(format!("estratti{index}"));
        fs::create_dir_all(&extracted)?;
        let request = format!("rdump / {}", extracted.display());
        debugfs(&["-R", &request], &volume)?;
        if fs::read(extracted.join(&prefix).join(SMALL))? != b"ci sta ovunque\n" {
            return Err(format!("file piccolo assente sul disco {index}").into());
        }
        if index == 2 {
            let report = fs::read_to_string(extracted.join("Recupero 1/Rapporto.txt"))?;
            println!("{report}");
            continue;
        }
        for file in 0..WHOLE {
            let name = format!("{prefix}foto {file}.raw");
            if fs::read(extracted.join(&name))? != content(file) {
                return Err(format!("contenuto inatteso: {name}").into());
            }
        }
        for lost in 0..LOST {
            // Di un file senza più contenuto restano nome e dimensione.
            let name = format!("{prefix}lavoro/perso {lost}.txt");
            if fs::read(extracted.join(&name))? != [0; 6] {
                return Err(format!("contenuto inatteso: {name}").into());
            }
        }
        if index == 1 && fs::read(extracted.join("nota.txt"))? != b"di qualcun altro\n" {
            return Err("un file che era sul disco del recupero è cambiato".into());
        }
    }
    Ok(())
}

/// Dopo la prova con la finestra: il disco è sano per Linux e conserva gli altri file, che mario ha anche tra i documenti
/// insieme al rapporto. Gli altri dischi non sono cambiati.
pub(crate) fn check_window(directory: &Path) -> Result<(), Error> {
    let volume = directory.join("controllo.img");
    let partition = &fs::read(path(directory, 0))?[FIRST as usize..];
    fs::write(&volume, partition)?;
    volume::check_filesystem(&volume)?;
    let repaired = directory.join("riparato");
    fs::create_dir_all(&repaired)?;
    debugfs(&["-R", &format!("rdump / {}", repaired.display())], &volume)?;
    let documents = volume::documents(directory, "1000")?;
    for folder in [repaired, documents.join("Recupero 1/File")] {
        for file in 0..WHOLE {
            let path = folder.join(format!("foto {file}.raw"));
            if fs::read(&path)? != content(file) {
                return Err(format!("contenuto inatteso: {}", path.display()).into());
            }
        }
    }
    let reports = [
        fs::read_to_string(documents.join("Riparazione 1.txt"))?,
        fs::read_to_string(volume::documents(directory, "1001")?.join("Riparazione 1.txt"))?,
    ];
    let done = reports.map(|report| report.matches("Eseguito: ").count());
    if done != [1, 2] {
        return Err(format!("eliminazioni nei rapporti: {done:?}").into());
    }
    Ok(())
}

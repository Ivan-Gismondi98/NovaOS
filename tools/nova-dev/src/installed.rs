//! Disco con due versioni del sistema, come lo preparerà l'installazione: le regole sono in
//! `boot/nova-boot-slots`.

use std::fs::{self, File};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use nova_boot_slots::{COPIES, STATE_PARTITION, Sector, Slot, State, Status};
use nova_diagnostics::REPORTED_FAILURE;
use nova_install_plan::{EFI_SYSTEM, SYSTEM_BOOT};
use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR};
use nova_system_image::Announcement;

use crate::architecture::Architecture;
use crate::desktop::Script;
use crate::scenario::Second;
use crate::{Error, disk, image, repository, volume};

const MIB: u64 = 1 << 20;
/// Partizioni nell'ordine in cui stanno sul disco: tipo, MiB e identificatore.
const LAYOUT: [(Guid, u64, u128); 7] = [
    (EFI_SYSTEM, 16, 0x11),
    (STATE_PARTITION, 1, 0x12),
    (SYSTEM_BOOT, 64, 0xa1),
    (LINUX_DATA, 64, 0xa2),
    (SYSTEM_BOOT, 64, 0xb1),
    (LINUX_DATA, 64, 0xb2),
    // Contiene anche una versione completa, da installare.
    (LINUX_DATA, 192, 0xd1),
];
const SELECTOR: usize = 0;
const STATE: usize = 1;
/// Partizioni di avvio e di sistema delle due versioni.
const SYSTEMS: [[usize; 2]; 2] = [[2, 3], [4, 5]];
const DATA: usize = 6;

const FIRST: [u32; 3] = [1, 0, 0];
const SECOND: [u32; 3] = [1, 1, 0];

/// Partizione che la prova dell'avvio protetto altera, vedere `secure_boot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// Programma che sceglie la versione.
    Selector,
    State,
    Boot(Slot),
    /// Servizi e programmi del sistema.
    System(Slot),
    Data,
}

impl Part {
    fn index(self) -> usize {
        match self {
            Self::Selector => SELECTOR,
            Self::State => STATE,
            Self::Boot(Slot::A) => SYSTEMS[0][0],
            Self::Boot(Slot::B) => SYSTEMS[1][0],
            Self::System(Slot::A) => SYSTEMS[0][1],
            Self::System(Slot::B) => SYSTEMS[1][1],
            Self::Data => DATA,
        }
    }
}

pub(crate) fn read_part(directory: &Path, part: Part) -> Result<Vec<u8>, Error> {
    let range = range(part.index());
    let mut content = vec![0; (range.end - range.start) as usize];
    File::open(disk::path(directory, 0))?.read_exact_at(&mut content, range.start)?;
    Ok(content)
}

pub(crate) fn write_part(directory: &Path, part: Part, content: &[u8]) -> Result<(), Error> {
    let range = range(part.index());
    if content.len() as u64 != range.end - range.start {
        return Err(format!("contenuto di lunghezza errata per {part:?}").into());
    }
    let disk = File::options().write(true).open(disk::path(directory, 0))?;
    Ok(disk.write_all_at(content, range.start)?)
}

/// Byte occupati da una partizione.
fn range(index: usize) -> std::ops::Range<u64> {
    let before: u64 = LAYOUT[..index].iter().map(|(_, size, _)| size).sum();
    let start = (1 + before) * MIB;
    start..start + LAYOUT[index].1 * MIB
}

fn id(index: usize) -> Guid {
    Guid::new(LAYOUT[index].2)
}

/// Volume preparato da [`create`] per una partizione.
pub(crate) fn part_file(directory: &Path, part: Part) -> PathBuf {
    file(directory, part.index())
}

fn file(directory: &Path, index: usize) -> PathBuf {
    directory.join(format!("partizione{index}.img"))
}

/// Prepara il disco: la prima versione funziona, la seconda dipende da `second`. `finish` completa i volumi di avvio.
pub(crate) fn create(
    directory: &Path,
    boot_image: &Path,
    programs: &[(&str, PathBuf)],
    second: Second,
    architecture: Architecture,
    finish: impl Fn(&Path) -> Result<(), Error>,
) -> Result<(), Error> {
    let [system, data] = match second {
        Second::Chosen => {
            volume::separate_desktop(directory, programs, Script::Updates, architecture)?
        }
        Second::Announced => {
            volume::separate_desktop(directory, programs, Script::Search, architecture)?
        }
        Second::Unused => {
            volume::separate_desktop(directory, programs, Script::Protected, architecture)?
        }
        _ => volume::separate_contents(directory, programs, architecture)?,
    };
    let format = |index: usize, content: &Path| {
        volume::format(content, &file(directory, index), LAYOUT[index].1 * MIB)
    };
    let prepare = |[boot, volume]: [usize; 2]| {
        let [boot, system_volume] = [boot, volume].map(|index| file(directory, index));
        volume::format_sealed(&system, &system_volume, LAYOUT[volume].1 * MIB)?;
        image::seal(boot_image, &system_volume, &boot)?;
        finish(&boot)
    };
    let version_file = system.join("programmi/versione.txt");
    if matches!(second, Second::Downloaded | Second::Published) {
        let test = volume::find(programs, "prova-pacchetti")?;
        for name in ["accesso", "sessione"] {
            volume::copy_program(test, &system.join("programmi").join(name))?;
        }
        fs::write(&version_file, "1.0.0")?;
    }
    let source = system.join("programmi/aggiornamenti.txt");
    if second == Second::Published {
        let search = "ricerca-aggiornamenti";
        fs::copy(
            volume::find(programs, search)?,
            system.join("programmi").join(search),
        )?;
    }
    let server = match second {
        Second::Published => Some("10.0.2.100".to_owned()),
        // La sessione non raggiunge la rete locale: serve un indirizzo di Internet, che è quello del router simulato.
        Second::Announced => Some(nova_net_simulator::PUBLIC.to_string()),
        _ => None,
    };
    if let Some(server) = server {
        let key = volume::system_key().public();
        fs::write(&source, format!("http://{server}/archivio {key}\n"))?;
    }
    prepare(SYSTEMS[0])?;
    match second {
        Second::Works
        | Second::Signed
        | Second::Damaged
        | Second::Failed
        | Second::Chosen
        | Second::Announced
        | Second::Unused => {}
        Second::Broken => fs::remove_dir_all(system.join("servizi/identita"))?,
        Second::Downloaded | Second::Published => fs::write(&version_file, "1.1.0")?,
    }
    prepare(SYSTEMS[1])?;
    if second.is_installed() {
        let [boot, volume] = SYSTEMS[1].map(|index| fs::read(file(directory, index)));
        let parts = [boot?, volume?];
        let image = nova_system_image::build(
            SECOND,
            architecture.processor(),
            [&parts[0], &parts[1]],
            &volume::system_key(),
        )
        .map_err(|error| format!("immagine non creata: {error:?}"))?;
        // Le finestre mostrano quanto è grande: serve alle immagini attese.
        fs::write(directory.join("grandezza.txt"), image.len().to_string())?;
        if matches!(second, Second::Published | Second::Announced) {
            publish(&volume::repository_path(directory), &image, architecture)?;
        } else if second == Second::Chosen {
            choose(&data, &image)?;
        } else {
            // Cartella del primo utente.
            let home = data.join("utenti/1000");
            fs::create_dir_all(&home)?;
            fs::write(home.join("sistema.nova"), image)?;
        }
    }
    let systems = SYSTEMS.map(|[boot, volume]| (id(boot), id(volume)));
    let mut state = State::new(systems, FIRST, id(DATA));
    let refused = |_| "stato delle versioni non preparato";
    if !second.is_installed() && second != Second::Unused {
        state.begin_update().map_err(refused)?;
        state.finish_update(SECOND).map_err(refused)?;
    }
    if second == Second::Failed {
        state.reject(Slot::B).map_err(refused)?;
    }
    let copies = COPIES.map(|_| state.next_copy());
    if let Some(failure) = state.failure() {
        let folder = data.join(nova_diagnostics::FOLDER);
        fs::write(folder.join(REPORTED_FAILURE), failure.to_string())?;
    }
    format(DATA, &data)?;

    let disk = File::create(disk::path(directory, 0))?;
    let size = range(DATA).end + MIB;
    disk.set_len(size)?;
    let partitions: Vec<_> = (0..LAYOUT.len())
        .map(|index| Partition {
            kind: LAYOUT[index].0,
            id: id(index),
            first: range(index).start / SECTOR as u64,
            sectors: LAYOUT[index].1 * MIB / SECTOR as u64,
        })
        .collect();
    let write = |sector, data: &Sector| disk.write_all_at(data, sector * SECTOR as u64);
    nova_partition::create(size / SECTOR as u64, Guid::new(0x10), &partitions, write)
        .map_err(|error| format!("tabella delle partizioni non creata: {error:?}"))?;

    let copy = |index: usize, source: &Path| -> Result<(), Error> {
        let content = fs::read(source)?;
        let range = range(index);
        if content.len() as u64 > range.end - range.start {
            return Err(format!("{} non entra nella partizione", source.display()).into());
        }
        // Le parti vuote restano tali: il file del disco occupa meno spazio.
        for (position, part) in (range.start..)
            .step_by(1 << 16)
            .zip(content.chunks(1 << 16))
        {
            if part.iter().any(|byte| *byte != 0) {
                disk.write_all_at(part, position)?;
            }
        }
        Ok(())
    };
    copy(SELECTOR, &image::selector_path(boot_image))?;
    for index in [SYSTEMS[0][0], SYSTEMS[0][1], DATA] {
        copy(index, &file(directory, index))?;
    }
    if second.is_installed() {
        // Resti di una versione precedente, da sostituire anche dove quella nuova è vuota.
        for index in SYSTEMS[1] {
            let range = range(index);
            for start in range.step_by(16 * MIB as usize) {
                disk.write_all_at(&[0xa5; SECTOR], start)?;
            }
        }
    } else {
        if second == Second::Damaged {
            image::damage_kernel(&file(directory, SYSTEMS[1][0]))?;
        }
        for index in SYSTEMS[1] {
            copy(index, &file(directory, index))?;
        }
    }

    for (sector, data) in copies {
        disk.write_all_at(&data, range(STATE).start + sector * SECTOR as u64)?;
    }
    Ok(())
}

/// Mette tra i documenti la nuova versione e due file da rifiutare: uno che non ne contiene una, e l'inizio di una con
/// la firma alterata.
fn choose(data: &Path, image: &[u8]) -> Result<(), Error> {
    let prefix = image.first_chunk().ok_or("immagine troppo corta")?;
    let length = nova_system_image::head_length(prefix)
        .map_err(|error| format!("intestazione errata: {error:?}"))?;
    let mut altered = image[..length].to_vec();
    altered[length - 1] ^= 1;
    volume::add_versions(
        data,
        &[
            ("alterata.nova", &altered),
            ("rovinata.nova", b"non una versione\n"),
            ("sistema.nova", image),
        ],
    )?;
    Ok(())
}

/// Prepara la cartella da cui si scarica una nuova versione. La prima connessione che la chiede si interrompe.
fn publish(folder: &Path, image: &[u8], architecture: Architecture) -> Result<(), Error> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let announcement = Announcement {
        processor: architecture.processor(),
        version: SECOND,
        expires: now + 24 * 60 * 60,
        length: image.len() as u64,
    };
    fs::create_dir_all(folder)?;
    fs::write(folder.join(announcement.image()), image)?;
    let data = announcement.build(&volume::system_key());
    fs::write(
        folder.join(Announcement::file(announcement.processor)),
        data,
    )?;
    fs::write(folder.join(repository::CUT), announcement.image())?;
    Ok(())
}

/// Controlla quale versione resta in uso, e il contenuto dei volumi.
pub(crate) fn check(directory: &Path, second: Second) -> Result<(), Error> {
    let (expected, status) = match second {
        Second::Works
        | Second::Signed
        | Second::Downloaded
        | Second::Chosen
        | Second::Published
        | Second::Announced => (Slot::B, Status::Confirmed),
        Second::Broken | Second::Failed => (Slot::A, Status::Failed),
        Second::Damaged => (Slot::A, Status::Trial(1)),
        Second::Unused => return Err("questo disco ha una sola versione".into()),
    };
    if matches!(second, Second::Published | Second::Announced)
        && !volume::repository_path(directory)
            .join(repository::RESUMED)
            .exists()
    {
        return Err("lo scaricamento interrotto non è ripreso da dove era arrivato".into());
    }
    let disk = File::open(disk::path(directory, 0))?;
    let state = State::read(|sector, data: &mut Sector| {
        disk.read_exact_at(data, range(STATE).start + sector * SECTOR as u64)
    })
    .map_err(|error| format!("stato delle versioni non letto: {error:?}"))?;
    if state.active() != expected || state.system(Slot::B).status != status {
        return Err(format!("stato delle versioni inatteso: {state:?}").into());
    }
    for index in [SYSTEMS[0][1], SYSTEMS[1][1], DATA] {
        let range = range(index);
        let mut content = vec![0; (range.end - range.start) as usize];
        disk.read_exact_at(&mut content, range.start)?;
        let path = file(directory, index);
        fs::write(&path, content)?;
        volume::check_filesystem(&path)?;
    }
    if let Some(failure) = state.failure() {
        let path = format!("/{}/{REPORTED_FAILURE}", nova_diagnostics::FOLDER);
        volume::expect_file(
            &file(directory, DATA),
            &path,
            failure.to_string().as_bytes(),
        )?;
    }
    // I dati non dipendono dalla versione: il registro li comprende tutti.
    let mut expected = Vec::new();
    if second.is_installed() {
        let refused = [
            "aggiornamenti amministrazione sconosciuto vietata",
            "aggiornamenti firma-diversa sistema vietata",
            "aggiornamenti versione-installata sistema fallita",
        ];
        let [stranger, signature, failure] = refused;
        let done = "aggiornamenti versione-installata sistema riuscita";
        let administrator = "aggiornamenti amministrazione mario riuscita";
        if second == Second::Published {
            // Un biglietto falso, uno scaricamento interrotto dall'utente e uno riuscito.
            expected.extend([stranger, administrator, administrator, done]);
        } else if second == Second::Announced {
            expected.extend([administrator, done]);
        } else if second == Second::Chosen {
            expected.extend([administrator, signature, administrator, done]);
        } else {
            expected.extend([stranger, administrator, stranger, signature, failure, done]);
        }
        expected.push("NOVA sessione-terminata mario riuscita");
    }
    if status == Status::Confirmed {
        expected.push("NOVA versione-confermata sistema riuscita");
    }
    if second == Second::Chosen {
        // Con la versione nuova entrano mario, che ne legge l'esito, e anna.
        expected.extend([
            "NOVA sessione-terminata mario riuscita",
            "NOVA sessione-terminata anna riuscita",
        ]);
    }
    if second == Second::Announced {
        expected.push("NOVA sessione-terminata mario riuscita");
    }
    if !second.is_installed() {
        expected.push("NOVA sessione-terminata ospite riuscita");
    }
    check_operations(&file(directory, DATA), &expected)
}

/// Controlla le operazioni registrate su versioni e sessioni.
pub(crate) fn check_operations(volume: &Path, expected: &[&str]) -> Result<(), Error> {
    let operations = volume::read_operations(volume)?;
    let is_relevant = |operation: &&str| {
        [
            "aggiornamenti ",
            "NOVA sessione-terminata ",
            "NOVA versione-",
        ]
        .iter()
        .any(|start| operation.starts_with(start))
    };
    let found: Vec<&str> = operations.iter().map(String::as_str).collect();
    let found: Vec<&str> = found.into_iter().filter(is_relevant).collect();
    if found != expected {
        return Err(format!("operazioni inattese: {found:#?}").into());
    }
    Ok(())
}

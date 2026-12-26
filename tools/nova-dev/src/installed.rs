//! Disco con due versioni del sistema, come lo preparerà l'installazione: le regole sono in
//! `boot/nova-boot-slots`.

use std::fs::{self, File};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use nova_boot_slots::{COPIES, STATE_PARTITION, Sector, Slot, State, Status};
use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR};

use crate::scenario::Second;
use crate::{Error, disk, image, volume};

const MIB: u64 = 1 << 20;
/// Partizione che il firmware cerca su ogni disco.
const EFI_SYSTEM: Guid = Guid::new(0xc12a_7328_f81f_11d2_ba4b_00a0_c93e_c93b);
/// Partizione con loader e kernel di una versione. Il firmware non la usa da solo.
const SYSTEM_BOOT: Guid = Guid::new(0x6b1f_3c52_9a0e_4d77_8f25_4e4f_5641_0002);

/// Partizioni nell'ordine in cui stanno sul disco: tipo, MiB e identificatore.
const LAYOUT: [(Guid, u64, u128); 7] = [
    (EFI_SYSTEM, 16, 0x11),
    (STATE_PARTITION, 1, 0x12),
    (SYSTEM_BOOT, 64, 0xa1),
    (LINUX_DATA, 64, 0xa2),
    (SYSTEM_BOOT, 64, 0xb1),
    (LINUX_DATA, 64, 0xb2),
    (LINUX_DATA, 64, 0xd1),
];
const SELECTOR: usize = 0;
const STATE: usize = 1;
/// Partizioni di avvio e di sistema delle due versioni.
const SYSTEMS: [[usize; 2]; 2] = [[2, 3], [4, 5]];
const DATA: usize = 6;

const FIRST: [u32; 3] = [1, 0, 0];
const SECOND: [u32; 3] = [1, 1, 0];

/// Byte occupati da una partizione.
fn range(index: usize) -> std::ops::Range<u64> {
    let before: u64 = LAYOUT[..index].iter().map(|(_, size, _)| size).sum();
    let start = (1 + before) * MIB;
    start..start + LAYOUT[index].1 * MIB
}

fn id(index: usize) -> Guid {
    Guid::new(LAYOUT[index].2)
}

fn file(directory: &Path, index: usize) -> PathBuf {
    directory.join(format!("partizione{index}.img"))
}

/// Prepara il disco: la prima versione funziona, la seconda dipende da `second`.
pub(crate) fn create(
    directory: &Path,
    boot_image: &Path,
    programs: &[(&str, PathBuf)],
    second: Second,
) -> Result<(), Error> {
    let [system, data] = volume::separate_contents(directory, programs)?;
    let format = |index: usize, content: &Path| {
        volume::format(content, &file(directory, index), LAYOUT[index].1 * MIB)
    };
    let version_file = system.join("programmi/versione.txt");
    if second == Second::Downloaded {
        let test = volume::find(programs, "prova-pacchetti")?;
        for name in ["accesso", "sessione"] {
            volume::copy_program(test, &system.join("programmi").join(name))?;
        }
        fs::write(&version_file, "1.0.0")?;
    }
    format(SYSTEMS[0][1], &system)?;
    match second {
        Second::Works => {}
        Second::Broken => fs::remove_dir_all(system.join("servizi/identita"))?,
        Second::Downloaded => fs::write(&version_file, "1.1.0")?,
    }
    format(SYSTEMS[1][1], &system)?;
    if second == Second::Downloaded {
        let parts = [
            fs::read(boot_image)?,
            fs::read(file(directory, SYSTEMS[1][1]))?,
        ];
        let image = nova_system_image::build(SECOND, [&parts[0], &parts[1]], &volume::system_key())
            .map_err(|error| format!("immagine non creata: {error:?}"))?;
        // Cartella del primo utente.
        let home = data.join("utenti/1000");
        fs::create_dir_all(&home)?;
        fs::write(home.join("sistema.nova"), image)?;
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
    copy(SYSTEMS[0][0], boot_image)?;
    for index in [SYSTEMS[0][1], DATA] {
        copy(index, &file(directory, index))?;
    }
    if second == Second::Downloaded {
        // Resti di una versione precedente, da sostituire anche dove quella nuova è vuota.
        for index in SYSTEMS[1] {
            let range = range(index);
            for start in range.step_by(16 * MIB as usize) {
                disk.write_all_at(&[0xa5; SECTOR], start)?;
            }
        }
    } else {
        copy(SYSTEMS[1][0], boot_image)?;
        copy(SYSTEMS[1][1], &file(directory, SYSTEMS[1][1]))?;
    }

    let systems = SYSTEMS.map(|[boot, volume]| (id(boot), id(volume)));
    let mut state = State::new(systems, FIRST, id(DATA));
    if second != Second::Downloaded {
        let refused = |_| "stato delle versioni non preparato";
        state.begin_update().map_err(refused)?;
        state.finish_update(SECOND).map_err(refused)?;
    }
    for _ in COPIES {
        let (sector, data) = state.next_copy();
        disk.write_all_at(&data, range(STATE).start + sector * SECTOR as u64)?;
    }
    Ok(())
}

/// Controlla quale versione resta in uso, e il contenuto dei volumi.
pub(crate) fn check(directory: &Path, second: Second) -> Result<(), Error> {
    let (expected, status) = match second {
        Second::Works | Second::Downloaded => (Slot::B, Status::Confirmed),
        Second::Broken => (Slot::A, Status::Failed),
    };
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
    // I dati non dipendono dalla versione: il registro li comprende tutti.
    let operations = volume::read_operations(&file(directory, DATA))?;
    let mut expected = Vec::new();
    if second == Second::Downloaded {
        expected.extend([
            "aggiornamenti amministrazione sconosciuto vietata",
            "aggiornamenti amministrazione mario riuscita",
            "aggiornamenti amministrazione sconosciuto vietata",
            "aggiornamenti firma-diversa sistema vietata",
            "aggiornamenti versione-installata sistema fallita",
            "aggiornamenti versione-installata sistema riuscita",
            "NOVA sessione-terminata mario riuscita",
        ]);
    }
    if status == Status::Confirmed {
        expected.push("NOVA versione-confermata sistema riuscita");
    }
    if second != Second::Downloaded {
        expected.push("NOVA sessione-terminata ospite riuscita");
    }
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

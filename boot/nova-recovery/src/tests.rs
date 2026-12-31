extern crate std;

use std::collections::BTreeMap;
use std::vec::Vec;

use nova_install_plan::{Mode, Plan, Role, Sizes};
use nova_package::{PublicKey, SecretKey};
use nova_partition::WINDOWS_DATA;
use nova_system_image::Processor;

use nova_encrypted_volume::Cost;

use super::*;

const SECTORS_PER_MIB: u64 = (1 << 20) / SECTOR as u64;
const SIZE: u64 = 180 * SECTORS_PER_MIB;
const FIRST: Version = [1, 0, 0];
const SECOND: Version = [1, 1, 0];

/// Settori diversi da zero e numero di scritture ancora ammesse.
#[derive(Clone)]
struct Device(BTreeMap<u64, Sector>, usize);

impl Disk for Device {
    fn sectors(&self) -> u64 {
        SIZE
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        for (position, data) in (sector..).zip(target.chunks_mut(SECTOR)) {
            assert!(position < SIZE);
            match self.0.get(&position) {
                Some(found) => data.copy_from_slice(found),
                None => data.fill(0),
            }
        }
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.flush()?;
        for (position, data) in (sector..).zip(source.chunks(SECTOR)) {
            assert!(position < SIZE);
            if data.iter().all(|byte| *byte == 0) {
                self.0.remove(&position);
            } else {
                self.0.insert(position, data.try_into().unwrap());
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.1 = self.1.checked_sub(1).ok_or(DiskError)?;
        Ok(())
    }
}

/// Immagine firmata: intestazione, contenuto e chiave.
struct System(Vec<u8>, Vec<u8>, PublicKey, Option<&'static [u8]>);

impl System {
    fn new(version: Version, byte: u8) -> Self {
        let secret = SecretKey::new(&[7; 32]);
        let parts = [vec![byte; BLOCK], vec![byte + 1; 2 * BLOCK]];
        let mut head =
            nova_system_image::build(version, Processor::OWN, [&parts[0], &parts[1]], &secret)
                .unwrap();
        let length = nova_system_image::head_length(head.first_chunk().unwrap()).unwrap();
        let content = head.split_off(length);
        Self(head, content, secret.public(), None)
    }

    fn image(&self) -> Image {
        Image::parse(&self.0, &self.2).unwrap()
    }

    fn source(&self) -> Source<'_> {
        Source {
            efi: &[3; 3000],
            head: &self.0,
            key: &self.2,
            old_start: self.3,
        }
    }

    fn content(&self) -> impl FnMut(&mut [u8]) -> bool {
        let mut rest = self.1.as_slice();
        move |target| {
            let Some((data, after)) = rest.split_at_checked(target.len()) else {
                return false;
            };
            target.copy_from_slice(data);
            rest = after;
            true
        }
    }

    fn reinstall(&self, device: &mut Device, report: &Report) -> Result<Version, Error> {
        reinstall(device, report, &self.source(), self.content(), |_, _| ())
    }
}

/// Disco con la prima versione installata.
fn installed() -> Device {
    installed_with(None)
}

fn installed_with(encryption: Option<nova_installer::Encryption<'_>>) -> Device {
    let mut device = Device(BTreeMap::new(), usize::MAX);
    let sizes = Sizes {
        boot: 2 * SECTORS_PER_MIB,
        system: 3 * SECTORS_PER_MIB,
        data: 32 * SECTORS_PER_MIB,
    };
    let found = nova_install_plan::inspect(SIZE, |sector, data| device.read(sector, data));
    let mut next = 0;
    let plan = Plan::new(found.unwrap(), Mode::WholeDisk, &sizes, || {
        next += 1;
        Guid::new(next)
    });
    let plan = plan.unwrap();
    let system = System::new(FIRST, 1);
    let source = system.source();
    let content = system.content();
    nova_installer::install(
        &mut device,
        &plan,
        &source,
        nova_installer::Data {
            folders: &["utenti"],
            encryption,
        },
        content,
        || 1,
        |_, _| (),
    )
    .unwrap();
    let report = inspect(&mut device).unwrap();
    let find = |role| plan.partitions().find(|(found, _)| *found == role);
    assert_eq!(find(Role::Data).unwrap().1, report.parts.data);
    assert_eq!(find(Role::Efi).unwrap().1, report.parts.efi);
    device
}

/// Aggiunge la seconda versione, che diventa attiva.
fn updated() -> Device {
    let mut device = installed();
    let report = inspect(&mut device).unwrap();
    let system = System::new(SECOND, 5);
    assert_eq!(system.reinstall(&mut device, &report), Ok(SECOND));
    device
}

fn content(device: &mut Device, partition: Partition) -> Vec<u8> {
    let mut content = vec![0; partition.sectors as usize * SECTOR];
    device.read(partition.first, &mut content).unwrap();
    content
}

/// Rovina i primi settori di una partizione.
fn damage(device: &mut Device, partition: Partition) {
    let garbage = [0xa5; 32 * SECTOR];
    device.write(partition.first, &garbage).unwrap();
}

fn active(report: &Report) -> Option<(Slot, Version)> {
    let state = report.state.as_ref()?;
    Some((state.active(), state.system(state.active()).version))
}

#[test]
fn healthy_disks_need_nothing() {
    let mut device = installed();
    let before = device.0.clone();
    device.1 = 0;
    let report = inspect(&mut device).unwrap();
    assert!(!report.is_table_damaged() && report.has_data);
    assert_eq!(active(&report), Some((Slot::A, FIRST)));
    assert_eq!(report.previous(), None);
    let image = System::new(FIRST, 1).image();
    assert_eq!(verify(&mut device, &report, Slot::A, &image), Ok(true));
    assert_eq!(verify(&mut device, &report, Slot::B, &image), Ok(false));
    let other = System::new(FIRST, 5).image();
    assert_eq!(verify(&mut device, &report, Slot::A, &other), Ok(false));

    assert_eq!(restore_table(&mut device, &report), Err(Error::NotAllowed));
    assert_eq!(switch(&mut device, &report), Err(Error::NotAllowed));
    assert!(device.0 == before);
}

#[test]
fn other_disks_are_not_recognized() {
    let mut device = Device(BTreeMap::new(), 0);
    assert_eq!(inspect(&mut device), Err(Error::Missing));
    let mut device = Device(BTreeMap::new(), usize::MAX);
    let other = Partition {
        kind: LINUX_DATA,
        id: Guid::new(1),
        first: 2048,
        sectors: 2048,
    };
    nova_partition::create(SIZE, Guid::new(2), &[other], |sector, data| {
        device.write(sector, data)
    })
    .unwrap();
    assert_eq!(inspect(&mut device), Err(Error::Missing));
}

#[test]
fn a_damaged_table_is_restored_first() {
    let mut device = installed();
    let healthy = device.0.clone();
    for sector in 0..34 {
        device.0.remove(&sector);
    }
    let report = inspect(&mut device).unwrap();
    assert!(report.is_table_damaged() && report.has_data);
    let system = System::new(SECOND, 5);
    let result = system.reinstall(&mut device, &report);
    assert_eq!(result, Err(Error::NotAllowed));
    restore_table(&mut device, &report).unwrap();
    assert!(device.0 == healthy);
    // Il resoconto non vale più.
    let result = system.reinstall(&mut device, &report);
    assert_eq!(result, Err(Error::Changed));
}

#[test]
fn the_previous_version_comes_back() {
    let mut device = updated();
    let report = inspect(&mut device).unwrap();
    assert_eq!(active(&report), Some((Slot::B, SECOND)));
    assert_eq!(report.previous(), Some(FIRST));
    assert_eq!(switch(&mut device, &report), Ok(FIRST));
    assert_eq!(switch(&mut device, &report), Err(Error::Changed));
    let report = inspect(&mut device).unwrap();
    assert_eq!(active(&report), Some((Slot::A, FIRST)));
    assert_eq!(report.previous(), Some(SECOND));
}

/// Senza stato, avvio e programmi restano solo i dati, che non cambiano.
#[test]
fn a_destroyed_system_is_reinstalled_without_touching_the_data() {
    let mut device = updated();
    let parts = inspect(&mut device).unwrap().parts;
    let data = content(&mut device, parts.data);
    for partition in [parts.efi, parts.state]
        .into_iter()
        .chain(parts.systems.into_iter().flatten())
    {
        damage(&mut device, partition);
    }
    let report = inspect(&mut device).unwrap();
    assert_eq!((report.state, report.parts), (None, parts));
    assert!(report.has_data);

    // Anche una versione meno recente: la sceglie chi ripara.
    let system = System::new(FIRST, 1);
    assert_eq!(system.reinstall(&mut device, &report), Ok(FIRST));
    let report = inspect(&mut device).unwrap();
    assert_eq!(active(&report), Some((Slot::A, FIRST)));
    assert_eq!(report.previous(), None);
    let image = system.image();
    assert_eq!(verify(&mut device, &report, Slot::A, &image), Ok(true));
    let efi = content(&mut device, parts.efi);
    assert!(efi.starts_with(&[3; 3000]));
    assert!(content(&mut device, parts.data) == data);
}

#[test]
fn wrong_images_change_nothing() {
    let mut device = installed();
    let report = inspect(&mut device).unwrap();
    device.1 = 0;
    let mut system = System::new(SECOND, 5);
    system.2 = SecretKey::new(&[8; 32]).public();
    let error = system.reinstall(&mut device, &report);
    assert!(matches!(
        error,
        Err(Error::Install(nova_installer::Error::Image(_)))
    ));
}

/// Un'interruzione in qualunque punto lascia avviabile la versione attiva, e si può ripetere.
#[test]
fn an_interrupted_reinstallation_can_be_repeated() {
    let start = updated();
    let report = inspect(&mut start.clone()).unwrap();
    let [first, second] = [System::new(FIRST, 1), System::new(SECOND, 5)];
    let mut left = 0;
    loop {
        let mut device = start.clone();
        device.1 = left;
        let result = first.reinstall(&mut device, &report);
        device.1 = usize::MAX;
        let after = inspect(&mut device).unwrap();
        assert!(after.has_data);
        let image = second.image();
        assert_eq!(verify(&mut device, &after, Slot::B, &image), Ok(true));
        let (slot, _) = active(&after).unwrap();
        if slot == Slot::A {
            let image = first.image();
            assert_eq!(verify(&mut device, &after, Slot::A, &image), Ok(true));
        } else {
            assert_eq!(first.reinstall(&mut device, &after), Ok(FIRST));
        }
        if result.is_ok() {
            assert_eq!(slot, Slot::A);
            break;
        }
        left += 1;
    }
    assert!(left > 8, "{left}");
}

/// Senza firmware UEFI si reinstalla sempre nel primo posto, e il disco parte solo quando il lavoro è finito.
#[test]
fn old_computers_start_from_the_first_slot() {
    const PROGRAM: &[u8] = &[7; 1200];
    let start = updated();
    let report = inspect(&mut start.clone()).unwrap();
    let mut system = System::new(FIRST, 1);
    system.3 = Some(PROGRAM);
    let data = content(&mut start.clone(), report.parts.data);
    for left in 0.. {
        let mut device = start.clone();
        device.1 = left;
        let is_done = system.reinstall(&mut device, &report).is_ok();
        device.1 = usize::MAX;
        let after = inspect(&mut device).unwrap();
        assert!(after.has_data);
        let starts = !old_start::is_absent(&mut device).unwrap();
        if starts {
            assert_eq!(active(&after), Some((Slot::A, FIRST)));
            assert_eq!(after.previous(), None);
            let image = system.image();
            assert_eq!(verify(&mut device, &after, Slot::A, &image), Ok(true));
            assert!(content(&mut device, after.parts.data) == data);
        }
        if is_done {
            assert!(starts && left > 8, "{left}");
            // Un'altra volta, con il programma già presente.
            assert_eq!(system.reinstall(&mut device, &after), Ok(FIRST));
            break;
        }
    }
}

#[test]
fn the_old_start_of_others_stays() {
    let mut device = installed();
    restore_old_start(&mut device, &[7; 1200]).unwrap();
    assert!(!old_start::is_absent(&mut device).unwrap());
    let before = device.0.clone();
    restore_old_start(&mut device, &[8; 1200]).unwrap();
    assert!(device.0 == before);
}

#[test]
fn damaged_data_is_repaired_only_when_asked() {
    let mut device = installed();
    let report = inspect(&mut device).unwrap();
    assert!(check_data(&mut device, &report).unwrap().is_clean());
    let before = content(&mut device, report.parts.data);

    // Le mappe dello spazio libero, indicate all'inizio del secondo blocco.
    let data = report.parts.data.first;
    let maps = u32::from_le_bytes(before[4096..4100].try_into().unwrap());
    let map = data + u64::from(maps) * 8;
    device.write(map, &[0; 4096]).unwrap();
    let damaged = device.0.clone();
    let report = inspect(&mut device).unwrap();
    let found = check_data(&mut device, &report).unwrap();
    assert_eq!(found.problems(), [Problem::Map(0)]);
    let losses = data_losses(&mut device, &report, || 1).unwrap();
    assert!(losses.list.is_empty() && !losses.is_partial);
    assert!(device.0 == damaged);

    let outcome = repair_data(&mut device, &report, || 1).unwrap();
    assert!(outcome.found == found && outcome.left.is_clean());
    // A parte la somma e lo stato, tutto torna com'era.
    assert!(content(&mut device, report.parts.data) == before);

    // Senza la descrizione, e senza una sua copia, non c'è nulla da correggere.
    damage(&mut device, report.parts.data);
    let damaged = device.0.clone();
    let report = inspect(&mut device).unwrap();
    assert!(!report.has_data);
    let error = repair_data(&mut device, &report, || 1).unwrap_err();
    assert_eq!(error, Error::Data(nova_ext4_check::Error::Damaged));
    assert!(device.0 == damaged);
}

fn name(text: &str) -> nova_vfs::Name<'_> {
    nova_vfs::Name::new(text.as_bytes()).unwrap()
}

/// Aggiunge un file in una cartella, che crea se manca.
fn add_file(device: &mut Device, partition: Partition, [folder, file]: [&str; 2], data: &[u8]) {
    let mut area = Area::new(device, partition);
    let mut files = Ext4FileSystem::mount(&mut area, || 1).unwrap();
    let root = files.root();
    let folder = match files.find(root, name(folder)) {
        Ok(found) => found.node,
        Err(_) => {
            let created = files.create(root, name(folder), nova_vfs::Kind::Directory);
            created.unwrap().node
        }
    };
    let file = files.create(folder, name(file), nova_vfs::Kind::File);
    files.write(file.unwrap().node, 0, data).unwrap();
    files.unmount().unwrap();
}

/// Contenuto di un file, se c'è.
fn read_file(files: &mut dyn FileSystem, path: &[&str]) -> Option<Vec<u8>> {
    let mut node = files.root();
    let mut length = 0;
    for part in path {
        let found = files.find(node, name(part)).ok()?;
        (node, length) = (found.node, found.length);
    }
    let mut data = vec![0; length as usize];
    files.read(node, 0, &mut data).unwrap();
    Some(data)
}

/// Un disco esterno vuoto. Con `kind` ha una tabella delle partizioni e una sola partizione di quel tipo.
fn external(kind: Option<Guid>, format: impl Fn(&mut Area<'_, Device>)) -> Device {
    let mut device = Device(BTreeMap::new(), usize::MAX);
    let mut partition = Partition {
        kind: WINDOWS_DATA,
        id: Guid::new(5),
        first: 0,
        sectors: SIZE,
    };
    if let Some(kind) = kind {
        partition = Partition {
            kind,
            first: 2048,
            sectors: SIZE - 4096,
            ..partition
        };
        let write = |sector, data: &Sector| device.write(sector, data);
        nova_partition::create(SIZE, Guid::new(6), &[partition], write).unwrap();
    }
    format(&mut Area::new(&mut device, partition));
    device
}

fn exfat(area: &mut Area<'_, Device>) {
    nova_fat::format_exfat(area, 7, "").unwrap();
}

fn ext4(area: &mut Area<'_, Device>) {
    nova_filesystem::format(area, || 1).unwrap();
}

/// Solo i documenti: né le applicazioni né le impostazioni del computer.
#[test]
fn documents_are_copied_before_any_repair() {
    let mut device = installed();
    let data = inspect(&mut device).unwrap().parts.data;
    let letter = vec![7; 70_000];
    add_file(&mut device, data, [HOMES, "lettera.txt"], &letter);
    add_file(&mut device, data, ["account", "utenti.txt"], b"segreto");
    for sector in 0..34 {
        device.0.remove(&sector);
    }
    let report = inspect(&mut device).unwrap();
    assert!(report.is_table_damaged());
    let before = device.0.clone();

    for (kind, format) in [
        (None, exfat as fn(&mut Area<'_, Device>)),
        (Some(WINDOWS_DATA), exfat),
        (Some(LINUX_DATA), ext4),
    ] {
        let mut target = external(kind, format);
        let untouched = target.0.clone();
        let found = destinations(&mut target).unwrap();
        assert!(target.0 == untouched);
        let [destination] = found[..] else {
            panic!("{found:?}");
        };
        assert!(destination.space.unwrap().free > 100 << 20);
        let mut save = || {
            let to = (&mut target, &destination);
            save_documents(&mut device, &report, to, || 1, &mut |_| ()).unwrap()
        };
        let first = save();
        assert_eq!(first.folder, "Documenti di NOVA OS");
        assert_eq!((first.rescued.files, first.rescued.is_whole()), (1, true));
        assert_eq!(save().folder, "Documenti di NOVA OS 2");
        assert!(device.0 == before);

        let area = &mut Area::new(&mut target, destination.partition);
        let files: &mut dyn FileSystem = if kind == Some(LINUX_DATA) {
            &mut Ext4FileSystem::mount(area, || 1).unwrap()
        } else {
            &mut nova_fat::FatFileSystem::mount(area).unwrap()
        };
        let mut read = |path: &[&str]| read_file(files, path);
        let copy = &first.folder[..];
        assert_eq!(
            read(&[copy, CONTENT, HOMES, "lettera.txt"]),
            Some(letter.clone())
        );
        assert_eq!(read(&[copy, CONTENT, "account"]), None);
        assert_eq!(read(&["Documenti di NOVA OS (incompleto)"]), None);
        assert!(read(&[copy, REPORT]).is_some());
    }
}

#[test]
fn unsuitable_disks_are_not_offered() {
    // Vuoto, senza alcun filesystem.
    let mut device = Device(BTreeMap::new(), usize::MAX);
    assert!(destinations(&mut device).is_err());
    let nothing = |_: &mut Area<'_, Device>| ();
    let found = destinations(&mut external(Some(WINDOWS_DATA), nothing)).unwrap();
    assert_eq!(found[0].space, None);
    let found = destinations(&mut external(Some(Guid::new(77)), nothing)).unwrap();
    assert_eq!(found, []);
    // Un altro NOVA OS.
    assert_eq!(destinations(&mut installed()), Ok(Vec::new()));
}

/// Una copia interrotta non sembra finita, e quella dopo non la tocca.
#[test]
fn an_interrupted_copy_is_recognizable() {
    let mut device = installed();
    let report = inspect(&mut device).unwrap();
    let letter = [HOMES, "lettera.txt"];
    add_file(&mut device, report.parts.data, letter, &[7; 70_000]);
    let start = external(Some(WINDOWS_DATA), exfat);
    let destination = destinations(&mut start.clone()).unwrap()[0];
    let mut has_partial = false;
    for left in 0.. {
        let mut target = start.clone();
        target.1 = left;
        let to = (&mut target, &destination);
        let result = save_documents(&mut device, &report, to, || 1, &mut |_| ());
        target.1 = usize::MAX;
        let mut area = Area::new(&mut target, destination.partition);
        let mut files = nova_fat::FatFileSystem::mount(&mut area).unwrap();
        let mut is_present = |path| {
            let root = files.root();
            files.find(root, name(path)).is_ok()
        };
        has_partial |= is_present("Documenti di NOVA OS (incompleto)");
        if result.is_ok() {
            assert!(is_present("Documenti di NOVA OS") && has_partial);
            break;
        }
        let is_target = matches!(result, Err(Error::Data(nova_ext4_check::Error::Target(_))));
        assert!(is_target, "{result:?}");
        assert!(left < 10_000);
    }
}

const PHRASE: &[u8] = b"una frase abbastanza lunga";
const RECOVERY: &str = "0123-4567-89AB-CDEF-GHJK-MNPQ-RSTV";
const MEMORY: u32 = 64;

fn encrypted() -> Device {
    let mut next = 0_u8;
    installed_with(Some(nova_installer::Encryption {
        phrase: PHRASE,
        recovery: RECOVERY.as_bytes(),
        cost: Cost {
            memory: MEMORY,
            passes: 1,
        },
        random: &mut |data| {
            for byte in data {
                next = next.wrapping_mul(5).wrapping_add(1);
                *byte = next;
            }
            Ok(())
        },
    }))
}

#[test]
fn the_right_phrase_opens_the_documents_to_repair_them() {
    let mut device = encrypted();
    let mut report = inspect(&mut device).unwrap();
    let before = device.0.clone();
    for (secret, error) in [
        (&b"un'altra frase"[..], Error::WrongSecret),
        (b"", Error::WrongSecret),
    ] {
        assert_eq!(unlock(&mut device, &mut report, secret, MEMORY), Err(error));
    }
    let refused = unlock(&mut device, &mut report, PHRASE, MEMORY - 1);
    assert_eq!(refused, Err(Error::Memory));
    assert!(report.is_locked() && !report.has_data);

    let typed = RECOVERY.replace('-', "").to_lowercase();
    for secret in [PHRASE, typed.as_bytes()] {
        let mut report = report.clone();
        assert_eq!(unlock(&mut device, &mut report, secret, MEMORY), Ok(()));
        assert!(report.is_encrypted && !report.is_locked() && report.has_data);
        assert_eq!(check_data(&mut device, &report).unwrap().total(), 0);
        assert!(!alloc::format!("{report:?}").contains("Zeroizing"));
    }
    assert!(device.0 == before);

    // La mappa dei blocchi usati, azzerata: si trova solo decifrando.
    unlock(&mut device, &mut report, PHRASE, MEMORY).unwrap();
    let partition = report.parts.data;
    {
        let mut area = Area::new(&mut device, partition);
        let mut data = report.open_data(&mut area).unwrap();
        let mut descriptors = [0; 4096];
        data.read(8, &mut descriptors).unwrap();
        let map = u32::from_le_bytes(*descriptors.first_chunk().unwrap());
        data.write(u64::from(map) * 8, &[0; 4096]).unwrap();
    }
    assert!(check_data(&mut device, &report).unwrap().total() > 0);
    let outcome = repair_data(&mut device, &report, || 1).unwrap();
    assert!(outcome.left.is_clean());
    assert_eq!(check_data(&mut device, &report).unwrap().total(), 0);

    // Dopo una correzione non si chiede di nuovo la frase, e sul disco i dati restano cifrati.
    let mut again = inspect(&mut device).unwrap();
    assert!(again.is_locked());
    again.keep_open(&mut device, &report);
    assert!(!again.is_locked() && again.has_data);
    // Un altro disco, con un'altra chiave.
    device.write(partition.first, &[0; 64 * SECTOR]).unwrap();
    assert!(check_data(&mut device, &report).is_err());
}

/// Per chi ripara, dati cifrati e dati rovinati si somigliano: scambiarli cancellerebbe tutto.
#[test]
fn encrypted_documents_are_left_alone() {
    let mut device = encrypted();
    let mut first = [0; SECTOR];
    let data = inspect(&mut device).unwrap().parts.data;
    device.read(data.first, &mut first).unwrap();
    // Anche se la prima intestazione è rovinata.
    for start in [first, [0; SECTOR]] {
        device.write(data.first, &start).unwrap();
        let before = device.0.clone();
        let report = inspect(&mut device).unwrap();
        assert!(report.is_encrypted && !report.has_data);
        let refused = Err(Error::Encrypted);
        assert_eq!(check_data(&mut device, &report).map(drop), refused);
        assert_eq!(repair_data(&mut device, &report, || 1).map(drop), refused);
        assert_eq!(data_losses(&mut device, &report, || 1).map(drop), refused);
        assert!(device.0 == before);
        // Il sistema invece si reinstalla.
        let system = System::new(SECOND, 5);
        let mut other = Device(device.0.clone(), usize::MAX);
        assert_eq!(system.reinstall(&mut other, &report), Ok(SECOND));
    }
}

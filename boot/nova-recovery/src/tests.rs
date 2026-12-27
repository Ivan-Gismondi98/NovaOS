extern crate std;

use std::collections::BTreeMap;
use std::vec::Vec;

use nova_install_plan::{Mode, Plan, Role, Sizes};
use nova_package::{PublicKey, SecretKey};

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
struct System(Vec<u8>, Vec<u8>, PublicKey);

impl System {
    fn new(version: Version, byte: u8) -> Self {
        let secret = SecretKey::new(&[7; 32]);
        let parts = [vec![byte; BLOCK], vec![byte + 1; 2 * BLOCK]];
        let mut head = nova_system_image::build(version, [&parts[0], &parts[1]], &secret).unwrap();
        let length = nova_system_image::head_length(head.first_chunk().unwrap()).unwrap();
        let content = head.split_off(length);
        Self(head, content, secret.public())
    }

    fn image(&self) -> Image {
        Image::parse(&self.0, &self.2).unwrap()
    }

    fn source(&self) -> Source<'_> {
        Source {
            efi: &[3; 3000],
            head: &self.0,
            key: &self.2,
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
        &["utenti"],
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

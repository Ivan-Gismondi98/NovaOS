extern crate std;

use std::collections::BTreeMap;
use std::string::String;
use std::vec::Vec;
use std::{format, vec};

use nova_install_plan::{Mode, Sizes, inspect};
use nova_package::SecretKey;
use nova_partition::{Guid, LINUX_DATA};
use nova_system_image::Processor;

use super::*;

const MIB: u64 = 1 << 20;
const SECTORS_PER_MIB: u64 = MIB / SECTOR as u64;
const SIZE: u64 = 260 * SECTORS_PER_MIB;
const VERSION: Version = [1, 2, 3];
const FOLDERS: [&str; 3] = ["utenti", "programmi", "programmi/applicazioni"];

/// Settori diversi da zero e numero di scritture ancora ammesse.
#[derive(Clone)]
struct Device {
    sectors: BTreeMap<u64, Sector>,
    left: usize,
    /// Settore che non conserva ciò che riceve.
    faulty: Option<u64>,
    /// Ultimo identificatore usato.
    last: u128,
}

impl Device {
    fn blank() -> Self {
        Self {
            sectors: BTreeMap::new(),
            left: usize::MAX,
            faulty: None,
            last: 1_000,
        }
    }

    /// Con la partizione di un altro sistema all'inizio.
    fn shared() -> Self {
        let mut device = Self::blank();
        let other = neighbor();
        nova_partition::create(SIZE, Guid::new(99), &[other], |sector, data| {
            device.write(sector, data)
        })
        .unwrap();
        for sector in other.first..other.first + other.sectors {
            device.write(sector, &[0x5a; SECTOR]).unwrap();
        }
        device
    }

    fn plan(&mut self, mode: Mode) -> Plan {
        let disk = inspect(SIZE, |sector, target| self.read(sector, target)).unwrap();
        let sizes = Sizes {
            boot: 4 * SECTORS_PER_MIB,
            system: 4 * SECTORS_PER_MIB,
            data: 32 * SECTORS_PER_MIB,
        };
        Plan::new(disk, mode, &sizes, || {
            self.last += 1;
            Guid::new(self.last)
        })
        .unwrap()
    }

    fn content(&mut self, partition: Partition, length: usize) -> Vec<u8> {
        let mut content = vec![0; length];
        self.read(partition.first, &mut content).unwrap();
        content
    }

    fn state(&mut self, plan: &Plan) -> Option<State> {
        let first = find(plan, Role::State).first;
        State::read(|sector, data: &mut Sector| self.read(first + sector, data)).ok()
    }
}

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
            match self.sectors.get(&position) {
                Some(found) => data.copy_from_slice(found),
                None => data.fill(0),
            }
        }
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.left = self.left.checked_sub(1).ok_or(DiskError)?;
        for (position, data) in (sector..).zip(source.chunks(SECTOR)) {
            assert!(position < SIZE);
            if self.faulty == Some(position) {
                continue;
            }
            if data.iter().all(|byte| *byte == 0) {
                self.sectors.remove(&position);
            } else {
                self.sectors.insert(position, data.try_into().unwrap());
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.left = self.left.checked_sub(1).ok_or(DiskError)?;
        Ok(())
    }
}

fn find(plan: &Plan, role: Role) -> Partition {
    let mut partitions = plan.partitions();
    partitions.find(|(found, _)| *found == role).unwrap().1
}

/// Immagine del sistema: intestazione, contenuto, chiave e parti di cui è composta.
struct System {
    head: Vec<u8>,
    content: Vec<u8>,
    key: PublicKey,
    parts: [Vec<u8>; 2],
    efi: Vec<u8>,
    /// Presente senza firmware UEFI.
    old_start: Option<Vec<u8>>,
}

impl System {
    fn new() -> Self {
        let mut parts = [vec![1; 2 * BLOCK], vec![2; 3 * BLOCK]];
        // I blocchi vuoti non fanno parte dell'immagine.
        parts[1][BLOCK..2 * BLOCK].fill(0);
        let secret = SecretKey::new(&[7; 32]);
        let mut head =
            nova_system_image::build(VERSION, Processor::OWN, [&parts[0], &parts[1]], &secret)
                .unwrap();
        let prefix = head.first_chunk().unwrap();
        let content = head.split_off(nova_system_image::head_length(prefix).unwrap());
        Self {
            head,
            content,
            key: secret.public(),
            parts,
            efi: vec![3; BLOCK + 700],
            old_start: None,
        }
    }

    fn install(&self, device: &mut Device, plan: &Plan) -> Result<Version, Error> {
        self.install_with(device, plan, None)
    }

    fn install_with(
        &self,
        device: &mut Device,
        plan: &Plan,
        encryption: Option<Encryption<'_>>,
    ) -> Result<Version, Error> {
        let source = Source {
            efi: &self.efi,
            head: &self.head,
            key: &self.key,
            old_start: self.old_start.as_deref(),
        };
        let mut rest = self.content.as_slice();
        let content = |target: &mut [u8]| match rest.split_at_checked(target.len()) {
            Some((data, after)) => {
                target.copy_from_slice(data);
                rest = after;
                true
            }
            None => false,
        };
        let mut last = 0;
        install(
            device,
            plan,
            &source,
            Data {
                folders: &FOLDERS,
                encryption,
            },
            content,
            || 1_000,
            |done, total| {
                assert!(last <= done && done <= total);
                last = done;
            },
        )
    }

    /// Controlla tutto ciò che serve per avviare e usare il sistema.
    fn check(&self, device: &mut Device, plan: &Plan) {
        let efi = device.content(find(plan, Role::Efi), 2 * BLOCK);
        assert!(efi.starts_with(&self.efi));
        for (role, part) in [Role::Boot(Slot::A), Role::System(Slot::A)]
            .into_iter()
            .zip(&self.parts)
        {
            assert!(device.content(find(plan, role), part.len()) == *part);
        }
        let state = device.state(plan).unwrap();
        assert_eq!(state.active(), Slot::A);
        assert!(!state.is_trial(Slot::A));
        let system = state.system(Slot::A);
        assert_eq!(system.version, VERSION);
        assert_eq!(system.boot, find(plan, Role::Boot(Slot::A)).id);
        assert_eq!(system.volume, find(plan, Role::System(Slot::A)).id);

        let partition = find(plan, Role::Data);
        check_folders(&mut Area::new(device, partition));
    }
}

fn check_folders(area: impl Disk) {
    {
        let mut volume = Ext4FileSystem::mount(area, || 2_000).unwrap();
        assert!(!volume.is_read_only());
        for path in FOLDERS {
            let mut directory = volume.root();
            for name in path.split('/') {
                let info = volume.find(directory, Name::new(name.as_bytes()).unwrap());
                let info = info.unwrap();
                assert_eq!(info.kind, Kind::Directory);
                directory = info.node;
            }
        }
        volume.unmount().unwrap();
    }
}

#[test]
fn installs_on_a_blank_disk() {
    let system = System::new();
    let mut device = Device::blank();
    let plan = device.plan(Mode::WholeDisk);
    assert_eq!(system.install(&mut device, &plan), Ok(VERSION));
    system.check(&mut device, &plan);
}

#[test]
fn installs_beside_another_system() {
    let system = System::new();
    let mut device = Device::shared();
    let plan = device.plan(Mode::FreeSpace);
    let before = device.content(neighbor(), MIB as usize);
    assert_eq!(system.install(&mut device, &plan), Ok(VERSION));
    system.check(&mut device, &plan);
    assert!(device.content(neighbor(), MIB as usize) == before);
}

fn neighbor() -> Partition {
    Partition {
        kind: LINUX_DATA,
        id: Guid::new(100),
        first: SECTORS_PER_MIB,
        sectors: SECTORS_PER_MIB,
    }
}

#[test]
fn replaces_a_previous_installation() {
    let system = System::new();
    let mut device = Device::blank();
    let plan = device.plan(Mode::WholeDisk);
    system.install(&mut device, &plan).unwrap();
    let plan = device.plan(Mode::WholeDisk);
    assert_eq!(system.install(&mut device, &plan), Ok(VERSION));
    system.check(&mut device, &plan);
}

/// Ogni rifiuto che si può prevedere arriva prima della prima scrittura.
#[test]
fn refuses_before_writing() {
    let check = |system: &System, expected: &str| {
        let mut device = Device::shared();
        let plan = device.plan(Mode::FreeSpace);
        device.left = 0;
        let error = system.install(&mut device, &plan).unwrap_err();
        let found: String = format!("{error:?}");
        assert!(found.starts_with(expected), "{found}");
    };
    let mut system = System::new();
    system.key = SecretKey::new(&[8; 32]).public();
    check(&system, "Image");

    let mut system = System::new();
    system.head[20] ^= 1;
    check(&system, "Image");

    let mut system = System::new();
    system.efi = vec![1; 100 * BLOCK + 1];
    check(&system, "Size");

    let mut system = System::new();
    let secret = SecretKey::new(&[7; 32]);
    system.head = nova_system_image::build(
        VERSION,
        Processor::OWN,
        [&[1; 5 * BLOCK], &[1; BLOCK]],
        &secret,
    )
    .unwrap();
    let length = nova_system_image::head_length(system.head.first_chunk().unwrap()).unwrap();
    system.head.truncate(length);
    check(&system, "Size");
}

#[test]
fn refuses_a_changed_disk() {
    let system = System::new();
    let mut device = Device::blank();
    let plan = device.plan(Mode::WholeDisk);
    device.write(5, &[1; SECTOR]).unwrap();
    device.left = 0;
    assert_eq!(system.install(&mut device, &plan), Err(Error::Changed));
}

/// Un'immagine alterata o incompleta non lascia un sistema avviabile.
#[test]
fn refuses_damaged_content() {
    let mut system = System::new();
    let last = system.content.len() - 1;
    system.content[last] ^= 1;
    let mut device = Device::blank();
    let plan = device.plan(Mode::WholeDisk);
    assert_eq!(system.install(&mut device, &plan), Err(Error::Content));
    assert!(device.state(&plan).is_none());

    system.content.truncate(last);
    let plan = device.plan(Mode::WholeDisk);
    assert_eq!(system.install(&mut device, &plan), Err(Error::Source));
    assert!(device.state(&plan).is_none());
}

#[test]
fn notices_a_faulty_disk() {
    let system = System::new();
    for role in [Role::Efi, Role::Boot(Slot::A), Role::System(Slot::A)] {
        let mut device = Device::blank();
        let plan = device.plan(Mode::WholeDisk);
        device.faulty = Some(find(&plan, role).first + 3);
        assert_eq!(system.install(&mut device, &plan), Err(Error::Content));
        assert!(device.state(&plan).is_none());
    }
}

/// Interrompe l'installazione a ogni scrittura: il disco si avvia solo se era completa.
fn interrupt(system: &System, start: &Device, plan: &Plan, mut check: impl FnMut(&mut Device)) {
    for left in 0.. {
        let mut device = start.clone();
        device.left = left;
        let result = system.install(&mut device, plan);
        device.left = usize::MAX;
        check(&mut device);
        if result.is_ok() {
            system.check(&mut device, plan);
            assert!(left > 50, "{left}");
            return;
        }
        // Uno stato precedente indica partizioni che non esistono più.
        let boot = find(plan, Role::Boot(Slot::A)).id;
        let state = device.state(plan);
        if state.is_some_and(|state| state.system(Slot::A).boot == boot) {
            system.check(&mut device, plan);
        }
    }
}

#[test]
fn interruptions_preserve_other_systems() {
    let mut start = Device::shared();
    let plan = start.plan(Mode::FreeSpace);
    interrupt(&System::new(), &start, &plan, |device| {
        let content = device.content(neighbor(), MIB as usize);
        assert!(content.iter().all(|byte| *byte == 0x5a));
    });
}

#[test]
fn interruptions_never_mix_installations() {
    let system = System::new();
    let mut start = Device::blank();
    let plan = start.plan(Mode::WholeDisk);
    system.install(&mut start, &plan).unwrap();
    let plan = start.plan(Mode::WholeDisk);
    interrupt(&system, &start, &plan, |_| ());
}

const PHRASE: &[u8] = b"una frase abbastanza lunga";
const RECOVERY: &[u8] = b"0123-4567";
const COST: Cost = Cost {
    memory: 64,
    passes: 1,
};

fn install_encrypted(device: &mut Device, plan: &Plan) -> Result<Version, Error> {
    let mut next = 0_u8;
    let encryption = Encryption {
        phrase: PHRASE,
        recovery: RECOVERY,
        cost: COST,
        random: &mut |data| {
            for byte in data {
                next = next.wrapping_mul(5).wrapping_add(1);
                *byte = next;
            }
            Ok(())
        },
    };
    System::new().install_with(device, plan, Some(encryption))
}

#[test]
fn encrypted_data_opens_with_both_secrets() {
    let mut device = Device::blank();
    let plan = device.plan(Mode::WholeDisk);
    assert_eq!(install_encrypted(&mut device, &plan), Ok(VERSION));
    let data = find(&plan, Role::Data);
    for secret in [PHRASE, RECOVERY] {
        let area = &mut Area::new(&mut device, data);
        let mut area = area;
        assert!(Ext4FileSystem::mount(&mut *area, || 1).is_err());
        let header = Header::read(&mut area).unwrap();
        let key = header.unlock(&mut area, secret, COST.memory).unwrap();
        check_folders(EncryptedDisk::new(area, &header, &key).unwrap());
    }
}

/// Anche con i dati cifrati il disco si avvia solo se l'installazione era completa.
#[test]
fn an_interrupted_encryption_does_not_start() {
    let mut start = Device::blank();
    let plan = start.plan(Mode::WholeDisk);
    let mut complete = start.clone();
    install_encrypted(&mut complete, &plan).unwrap();
    let mut count = 0;
    // Ogni prova ricava le chiavi: bastano alcune interruzioni, sparse su tutto il lavoro.
    for left in (0..).step_by(7) {
        let mut device = start.clone();
        device.left = left;
        let is_done = install_encrypted(&mut device, &plan).is_ok();
        device.left = usize::MAX;
        if is_done {
            break;
        }
        count += 1;
        if device.state(&plan).is_some() {
            // Manca solo la seconda copia dello stato.
            let data = find(&plan, Role::Data);
            let mut area = &mut Area::new(&mut device, data);
            let header = Header::read(&mut area).unwrap();
            assert!(header.unlock(&mut area, PHRASE, COST.memory).is_ok());
        }
    }
    assert!(count > 10, "{count}");
}

fn without_uefi() -> System {
    System {
        old_start: Some((0..1500).map(|index| (index % 251) as u8 + 1).collect()),
        ..System::new()
    }
}

/// Il disco si avvia solo quando l'installazione è completa, e l'identificatore e le partizioni restano nel primo settore.
#[test]
fn old_computers_start_only_from_a_complete_installation() {
    let system = without_uefi();
    let program = system.old_start.clone().unwrap();
    let mut start = Device::blank();
    let plan = start.plan(Mode::WholeDisk);
    // Anche quando ne sostituisce un'altra.
    system.install(&mut start, &plan).unwrap();
    let plan = start.plan(Mode::WholeDisk);
    let before = start.sectors[&0];
    interrupt(&system, &start, &plan, |device| {
        let mut first = [0; SECTOR];
        device.read(0, &mut first).unwrap();
        let state = device.state(&plan);
        let boot = find(&plan, Role::Boot(Slot::A)).id;
        let is_new = state.is_some_and(|state| state.system(Slot::A).boot == boot);
        // Finché il disco non cambia, parte il sistema di prima.
        assert!(first[..218] == [0; 218] || is_new || first == before);
    });

    let mut device = start.clone();
    system.install(&mut device, &plan).unwrap();
    let mut first = [0; SECTOR];
    device.read(0, &mut first).unwrap();
    assert_eq!(first[..218], program[..218]);
    assert_eq!(first[0x1a4..][..8], (34 * SECTOR as u64).to_le_bytes());
    assert_eq!((first[450], &first[510..]), (0xee, &program[510..512]));
    let mut rest = [0; 2 * SECTOR];
    device.read(old_start::POSITION, &mut rest).unwrap();
    assert_eq!(rest[..988], program[512..]);
    system.check(&mut device, &plan);
}

/// Il programma di avvio è uno solo per disco: non si prende il posto di quello di un altro sistema.
#[test]
fn old_computers_need_the_whole_disk() {
    let mut system = without_uefi();
    let mut device = Device::shared();
    let plan = device.plan(Mode::FreeSpace);
    device.left = 0;
    let result = system.install(&mut device, &plan);
    assert_eq!(result, Err(Error::Shared));

    let mut device = Device::blank();
    let plan = device.plan(Mode::WholeDisk);
    device.left = 0;
    for length in [100, MIB as usize] {
        system.old_start = Some(vec![1; length]);
        assert_eq!(system.install(&mut device, &plan), Err(Error::Size));
    }
}

#[test]
fn the_old_start_keeps_the_partitions() {
    let mut sector = [7; SECTOR];
    sector[510..].copy_from_slice(&[0x55, 0xaa]);
    let mut program = vec![1; SECTOR + 100];
    program[510..512].copy_from_slice(&[0x55, 0xaa]);
    let (new, rest) = old_start::merge(&sector, &program).unwrap();
    assert_eq!(new[..218], program[..218]);
    assert_eq!(new[440..], sector[440..]);
    assert_eq!(new[0x1a4..0x1ac], (34 * 512_u64).to_le_bytes());
    assert_eq!(rest, &program[SECTOR..]);
    // La prima partizione comincia dopo un MiB.
    assert!(old_start::merge(&sector, &vec![1; 1 << 20]).is_none());
    assert!(old_start::merge(&sector, &[1; 100]).is_none());
}

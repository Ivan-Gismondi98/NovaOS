extern crate std;
use core::cell::RefCell;
use std::collections::BTreeMap;
use std::vec;

use super::*;

const GIB: u64 = 1024 * ALIGNMENT;
const SIZE: u64 = 64 * GIB;
const VERSION: Version = [1, 0, 0];

/// Settori diversi da zero e numero di scritture ancora ammesse.
#[derive(Clone)]
struct Device(RefCell<BTreeMap<u64, Sector>>, RefCell<usize>);

impl Device {
    fn blank() -> Self {
        Self(RefCell::default(), RefCell::new(usize::MAX))
    }

    fn with(partitions: &[Partition]) -> Self {
        let device = Self::blank();
        let write = |position, sector: &Sector| device.write(position, sector);
        nova_partition::create(SIZE, Guid::new(99), partitions, write).unwrap();
        device
    }

    fn read(&self, position: u64, target: &mut Sector) -> Result<(), ()> {
        assert!(position < SIZE);
        let sectors = self.0.borrow();
        *target = sectors.get(&position).copied().unwrap_or([0; SECTOR]);
        Ok(())
    }

    fn write(&self, position: u64, source: &Sector) -> Result<(), ()> {
        assert!(position < SIZE);
        let mut left = self.1.borrow_mut();
        *left = left.checked_sub(1).ok_or(())?;
        self.0.borrow_mut().insert(position, *source);
        Ok(())
    }

    fn inspect(&self) -> Disk {
        inspect(SIZE, |position, target| self.read(position, target)).unwrap()
    }

    fn plan(&self, mode: Mode) -> Result<Plan, Refusal> {
        let mut next = 0;
        Plan::new(self.inspect(), mode, &sizes(), || {
            next += 1;
            Guid::new(next)
        })
    }

    fn apply(&self, plan: &Plan) -> Result<(), Error<()>> {
        plan.apply(
            |position, target| self.read(position, target),
            |position, source| self.write(position, source),
        )
    }

    fn partitions(&self) -> Vec<Partition> {
        match self.inspect().content {
            Content::Partitions(table) => table.partitions.into_iter().flatten().collect(),
            other => panic!("{other:?}"),
        }
    }
}

fn sizes() -> Sizes {
    Sizes::for_system(40 << 20, 3 << 30)
}

fn partition(id: u128, first: u64, sectors: u64) -> Partition {
    Partition {
        kind: LINUX_DATA,
        id: Guid::new(id),
        first,
        sectors,
    }
}

/// Partizioni di un altro sistema: restano liberi 40 GiB in mezzo e 2 alla fine.
fn others() -> [Partition; 2] {
    [
        partition(101, 34, 10 * GIB),
        partition(102, 50 * GIB + 100, 12 * GIB - 100),
    ]
}

#[test]
fn sizes_leave_room_for_updates() {
    let sizes = sizes();
    assert_eq!(sizes.boot, 256 * ALIGNMENT);
    assert_eq!(sizes.system, 6 * GIB);
    let small = Sizes::for_system(1, 1);
    assert_eq!(small.system, 4 * GIB);
    let large = Sizes::for_system((200 << 20) + 1, 0);
    assert_eq!(large.boot, 401 * ALIGNMENT);
}

#[test]
fn blank_disks_are_used_entirely() {
    let device = Device::blank();
    assert_eq!(device.inspect().content, Content::Blank);
    let plan = device.plan(Mode::WholeDisk).unwrap();
    let steps = plan.steps();
    assert_eq!(steps.len(), ROLES.len());
    assert!(!steps.iter().any(Step::is_destructive));
    device.apply(&plan).unwrap();

    let found = device.partitions();
    let expected: Vec<_> = plan.partitions().map(|(_, partition)| partition).collect();
    assert_eq!(found, expected);
    let mut next = ALIGNMENT;
    for partition in &found {
        assert_eq!(partition.first, next);
        assert!(partition.sectors.is_multiple_of(ALIGNMENT));
        next += partition.sectors;
    }
    // Resta fuori solo ciò che serve all'allineamento e alla seconda copia.
    assert!((SIZE - 2 * ALIGNMENT..SIZE).contains(&next));

    let state = plan.state(VERSION);
    assert_eq!(state.system(Slot::A).boot, found[2].id);
    assert_eq!(state.system(Slot::A).version, VERSION);
    assert_eq!(state.system(Slot::B).volume, found[5].id);
    assert_eq!(state.data, found[6].id);
}

#[test]
fn losses_are_listed_before_they_happen() {
    let device = Device::with(&others());
    let plan = device.plan(Mode::WholeDisk).unwrap();
    let steps = plan.steps();
    let lost: Vec<_> = steps.iter().filter(|step| step.is_destructive()).collect();
    let [first, second] = others();
    let erase = |number, partition| Step::Erase { number, partition };
    assert_eq!(lost, [&erase(1, first), &erase(2, second)]);
    assert_eq!(&steps[..2], [erase(1, first), erase(2, second)]);
    device.apply(&plan).unwrap();
    assert_eq!(device.partitions().len(), ROLES.len());

    // Un contenuto sconosciuto: un filesystem senza partizioni, o una tabella di altro tipo.
    for position in [0, 2, 2047] {
        let device = Device::blank();
        device.write(position, &[7; SECTOR]).unwrap();
        assert_eq!(device.inspect().content, Content::Unknown);
        let plan = device.plan(Mode::WholeDisk).unwrap();
        assert_eq!(plan.steps()[0], Step::EraseUnknown);
        assert_eq!(device.plan(Mode::FreeSpace), Err(Refusal::Table));
    }
}

#[test]
fn other_systems_are_not_touched() {
    let device = Device::with(&others());
    let plan = device.plan(Mode::FreeSpace).unwrap();
    let steps = plan.steps();
    assert!(!steps.iter().any(Step::is_destructive));
    assert!(matches!(steps[1], Step::Keep { number: 2, partition } if partition == others()[1]));
    device.apply(&plan).unwrap();
    let found = device.partitions();
    assert_eq!(found[..2], others());
    // Lo spazio libero più grande, dopo la fine della prima partizione.
    assert_eq!(found[2].first, 10 * GIB + ALIGNMENT);
    let last = found[8];
    assert!(last.first + last.sectors <= others()[1].first);
    assert!(last.first + last.sectors + ALIGNMENT > others()[1].first);
    assert_eq!(found.len(), 2 + ROLES.len());

    // Una seconda installazione non trova altro spazio.
    let refusal = device.plan(Mode::FreeSpace).unwrap_err();
    assert!(matches!(refusal, Refusal::Space { needed, available } if available < needed));
    assert_eq!(Device::blank().plan(Mode::FreeSpace), Err(Refusal::Table));
}

#[test]
fn nothing_is_written_if_the_disk_changed() {
    for mode in [Mode::WholeDisk, Mode::FreeSpace] {
        let device = Device::with(&others());
        let plan = device.plan(mode).unwrap();
        // Un altro programma crea una partizione, oppure cambia soltanto il programma di avvio.
        let other = Device::with(&others()[..1]);
        let before = other.0.borrow().clone();
        assert_eq!(other.apply(&plan), Err(Error::Changed));
        assert_eq!(*other.0.borrow(), before);
        let mut sector = [0; SECTOR];
        device.read(0, &mut sector).unwrap();
        sector[3] ^= 1;
        device.write(0, &sector).unwrap();
        let before = device.0.borrow().clone();
        assert_eq!(device.apply(&plan), Err(Error::Changed));
        assert_eq!(*device.0.borrow(), before);
    }
}

#[test]
fn interruptions_never_lose_other_systems() {
    let mut limit = 0;
    loop {
        let device = Device::with(&others());
        let plan = device.plan(Mode::FreeSpace).unwrap();
        *device.1.borrow_mut() = limit;
        let result = device.apply(&plan);
        assert_eq!(device.partitions()[..2], others(), "{limit}");
        if result.is_ok() {
            break;
        }
        assert_eq!(result, Err(Error::Disk(())));
        limit += 1;
    }
    assert_eq!(limit, 66);
}

#[test]
fn impossible_plans_are_refused() {
    let small = Disk {
        sectors: 8 * GIB,
        content: Content::Blank,
        checksum: 0,
    };
    let plan = Plan::new(small, Mode::WholeDisk, &sizes(), || Guid::new(1));
    assert!(matches!(plan, Err(Refusal::Space { .. })));
    for sectors in [0, 1, 40, 5000] {
        let disk = Disk {
            sectors,
            content: Content::Blank,
            checksum: 0,
        };
        let plan = Plan::new(disk, Mode::WholeDisk, &sizes(), || Guid::new(1));
        assert!(matches!(plan, Err(Refusal::Space { .. })));
    }
    // Identificatori ripetuti, vuoti o già sul disco.
    let device = Device::with(&others());
    for identifiers in [
        vec![1; 8],
        vec![1, 2, 3, 0, 5, 6, 7, 8],
        (95..103).collect(),
    ] {
        let mut identifiers = identifiers.into_iter().map(Guid::new);
        let plan = Plan::new(device.inspect(), Mode::FreeSpace, &sizes(), || {
            identifiers.next().unwrap()
        });
        assert_eq!(plan, Err(Refusal::Identifiers));
    }
    let many: Vec<_> = (0..122)
        .map(|index| partition(200 + u128::from(index), 34 + index, 1))
        .collect();
    let plan = Device::with(&many).plan(Mode::FreeSpace);
    assert_eq!(plan, Err(Refusal::Partitions));
}

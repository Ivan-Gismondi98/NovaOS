extern crate std;
use core::cell::RefCell;
use core::convert::Infallible;
use std::collections::BTreeMap;
use std::vec;
use std::vec::Vec;

use super::*;

// Tabella creata da `sfdisk` 2.39.3 su un disco di 16 MiB.
const SECTORS: u64 = 32768;
const HEADER: &str = "\
    4546492050415254000001005c00000035f01b55000000000100000000000000\
    ff7f0000000000000008000000000000de7f0000000000001111111122223333\
    445566778899aabb020000000000000080000000800000001a8fe523";
const ENTRIES: &str = "\
    28732ac11ff8d211ba4b00a0c93ec93baaaaaaaa000000000000000000000001\
    0008000000000000ff1700000000000000000000000000006100760076006900\
    6f00000000000000000000000000000000000000000000000000000000000000\
    0000000000000000000000000000000000000000000000000000000000000000\
    af3dc60f838472478e793d69d8477de4aaaaaaaa000000000000000000000002\
    0020000000000000ff5f00000000000000000000000000006400610074006900\
    0000000000000000000000000000000000000000000000000000000000000000\
    0000000000000000000000000000000000000000000000000000000000000000";
const BACKUP: &str = "\
    4546492050415254000001005c0000008ba1edac00000000ff7f000000000000\
    01000000000000000008000000000000de7f0000000000001111111122223333\
    445566778899aabbdf7f00000000000080000000800000001a8fe523";
const DISK: Guid = Guid::new(0x11111111_2222_3333_4455_66778899aabb);
const BOOT: Partition = Partition {
    kind: Guid::new(0xc12a7328_f81f_11d2_ba4b_00a0c93ec93b),
    id: Guid::new(0xaaaaaaaa_0000_0000_0000_000000000001),
    first: 2048,
    sectors: 4096,
};
const DATA: Partition = Partition {
    kind: LINUX_DATA,
    id: Guid::new(0xaaaaaaaa_0000_0000_0000_000000000002),
    first: 8192,
    sectors: 16384,
};

/// Settori diversi da zero.
type Disk = BTreeMap<u64, Sector>;

fn sector(text: &str) -> Sector {
    let digits: Vec<u8> = text.bytes().filter(u8::is_ascii_hexdigit).collect();
    let mut sector = [0; SECTOR];
    for (byte, digits) in sector.iter_mut().zip(digits.as_chunks::<2>().0) {
        let digits = str::from_utf8(digits).unwrap();
        *byte = u8::from_str_radix(digits, 16).unwrap();
    }
    sector
}

fn foreign_disk() -> Disk {
    let entries = sector(ENTRIES);
    Disk::from([
        (1, sector(HEADER)),
        (2, entries),
        (SECTORS - 33, entries),
        (SECTORS - 1, sector(BACKUP)),
    ])
}

fn read_disk(disk: &Disk) -> Result<Table, Error<Infallible>> {
    read(SECTORS, |position, target| {
        assert!(position < SECTORS);
        *target = disk.get(&position).copied().unwrap_or([0; SECTOR]);
        Ok(())
    })
}

fn create_disk(sectors: u64, partitions: &[Partition]) -> Result<Disk, Error<Infallible>> {
    let mut disk = Disk::new();
    create(sectors, DISK, partitions, |position, source| {
        assert!(position < sectors && disk.insert(position, *source).is_none());
        Ok(())
    })?;
    Ok(disk)
}

fn expect(table: &Table, from_backup: bool) {
    let found: Vec<_> = table.partitions.iter().flatten().collect();
    assert_eq!(found, [&BOOT, &DATA]);
    assert_eq!(table.partitions[1], Some(DATA));
    assert_eq!(table.from_backup, from_backup);
}

/// Modifica un'intestazione e ne ricalcola il controllo.
fn edit(sector: &mut Sector, offset: usize, bytes: &[u8]) {
    sector[offset..offset + bytes.len()].copy_from_slice(bytes);
    sector[16..20].fill(0);
    let checksum = crc32(0, &sector[..HEADER_LENGTH]);
    sector[16..20].copy_from_slice(&checksum.to_le_bytes());
}

const HEADER_LENGTH: usize = super::HEADER;

#[test]
fn tables_of_other_systems_are_read() {
    expect(&read_disk(&foreign_disk()).unwrap(), false);
}

#[test]
fn damage_to_one_copy_is_recovered() {
    for position in [1, 2] {
        for offset in [0, 8, 16, 40, 57, 72, 88] {
            let mut disk = foreign_disk();
            disk.get_mut(&position).unwrap()[offset] ^= 1;
            expect(&read_disk(&disk).unwrap(), true);
        }
    }
    let mut disk = foreign_disk();
    disk.get_mut(&1).unwrap()[40] ^= 1;
    disk.get_mut(&(SECTORS - 33)).unwrap()[40] ^= 1;
    assert_eq!(read_disk(&disk), Err(Error::Damaged));
    // Una copia assente non nasconde che l'altra è danneggiata.
    disk.remove(&(SECTORS - 1));
    assert_eq!(read_disk(&disk), Err(Error::Damaged));
    assert_eq!(read_disk(&Disk::new()), Err(Error::Missing));
}

#[test]
fn false_values_with_a_valid_checksum_are_refused() {
    for (offset, bytes) in [
        // Posizione, altra copia, primo e ultimo settore, elenco.
        (24, 2_u64),
        (32, SECTORS),
        (40, u64::MAX),
        (48, SECTORS),
        (72, 0),
        (72, 1),
        (72, 3000),
        (72, u64::MAX),
        (72, SECTORS - 1),
    ] {
        let mut disk = foreign_disk();
        disk.remove(&(SECTORS - 1));
        edit(disk.get_mut(&1).unwrap(), offset, &bytes.to_le_bytes());
        assert_eq!(read_disk(&disk), Err(Error::Damaged), "{offset} {bytes}");
    }
    for (offset, value) in [(8, 0x0002_0000_u32), (80, 129), (84, 256)] {
        let mut disk = foreign_disk();
        edit(disk.get_mut(&1).unwrap(), offset, &value.to_le_bytes());
        assert_eq!(read_disk(&disk), Err(Error::Unsupported));
    }
    // Partizioni fuori dal disco, al contrario o sovrapposte.
    for (offset, value) in [
        (32, 5_u64),
        (40, SECTORS),
        (32, 7000),
        (160, 6000),
        (168, 8191),
        (168, u64::MAX),
    ] {
        let mut disk = foreign_disk();
        disk.remove(&(SECTORS - 1));
        let entries = disk.get_mut(&2).unwrap();
        entries[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        let empty = [0; SECTOR];
        let checksum = (0..ENTRY_SECTORS).fold(0, |checksum, index| {
            crc32(checksum, disk.get(&(2 + index)).unwrap_or(&empty))
        });
        edit(disk.get_mut(&1).unwrap(), 88, &checksum.to_le_bytes());
        assert_eq!(read_disk(&disk), Err(Error::Damaged), "{offset} {value}");
    }
}

#[test]
fn created_tables_are_read_back() {
    let disk = create_disk(SECTORS, &[BOOT, DATA]).unwrap();
    expect(&read_disk(&disk).unwrap(), false);
    let record = disk[&0];
    assert_eq!(record[450], 0xee);
    assert_eq!(record[510..], [0x55, 0xaa]);

    let moved = |first, sectors| Partition {
        first,
        sectors,
        ..DATA
    };
    for partitions in [
        &[moved(33, 1)][..],
        &[moved(2048, 0)],
        &[moved(2048, SECTORS)],
        &[moved(u64::MAX, 2)],
        &[BOOT, moved(6143, 10)],
        &[BOOT; MAX_PARTITIONS + 1],
    ] {
        assert_eq!(create_disk(SECTORS, partitions), Err(Error::Layout));
    }
    assert_eq!(create_disk(67, &[]), Err(Error::Unsupported));
    assert!(create_disk(68, &[]).is_ok());
}

/// Aggiunge partizioni e si ferma dopo `limit` scritture.
fn add_to(disk: &mut Disk, partitions: &[Partition], limit: usize) -> Result<(), Error<()>> {
    let expected = read_disk(disk).unwrap();
    let disk = RefCell::new(disk);
    let mut count = 0;
    add(
        SECTORS,
        &expected,
        partitions,
        |position, target| {
            let disk = disk.borrow();
            *target = disk.get(&position).copied().unwrap_or([0; SECTOR]);
            Ok(())
        },
        |position, source| {
            if count == limit {
                return Err(());
            }
            count += 1;
            disk.borrow_mut().insert(position, *source);
            Ok(())
        },
    )
}

const ADDED: [Partition; 2] = [
    Partition {
        kind: LINUX_DATA,
        id: Guid::new(0xaaaaaaaa_0000_0000_0000_000000000003),
        first: 6144,
        sectors: 2048,
    },
    Partition {
        kind: LINUX_DATA,
        id: Guid::new(0xaaaaaaaa_0000_0000_0000_000000000004),
        first: 24576,
        sectors: 1024,
    },
];

#[test]
fn added_partitions_leave_the_others_untouched() {
    let mut disk = foreign_disk();
    add_to(&mut disk, &ADDED, usize::MAX).unwrap();
    for from_backup in [false, true] {
        let table = read_disk(&disk).unwrap();
        assert_eq!(table.from_backup, from_backup);
        let found: Vec<_> = table.partitions.iter().flatten().copied().collect();
        assert_eq!(found, [BOOT, DATA, ADDED[0], ADDED[1]]);
        // Anche nomi e identificatore del disco.
        assert_eq!(disk[&2][..256], sector(ENTRIES)[..256]);
        assert_eq!(disk[&2], disk[&(SECTORS - 33)]);
        disk.get_mut(&1).unwrap()[57] ^= 1;
    }
    disk.get_mut(&1).unwrap()[57] ^= 1;
    assert!(!disk.contains_key(&0));
}

#[test]
fn interrupted_additions_leave_a_valid_table() {
    let old = read_disk(&foreign_disk()).unwrap();
    let mut complete = foreign_disk();
    add_to(&mut complete, &ADDED, usize::MAX).unwrap();
    let new = read_disk(&complete).unwrap();
    let mut results = [0; 2];
    for limit in 0..2 * (ENTRY_SECTORS as usize + 1) {
        let mut disk = foreign_disk();
        assert_eq!(add_to(&mut disk, &ADDED, limit), Err(Error::Disk(())));
        let table = read_disk(&disk).unwrap();
        let is_new = table.partitions == new.partitions;
        assert!(is_new || table.partitions == old.partitions, "{limit}");
        results[usize::from(is_new)] += 1;
        // Si può riprovare, se la prima copia è ancora quella vecchia.
        if !is_new {
            add_to(&mut disk, &ADDED, usize::MAX).unwrap();
            assert_eq!(read_disk(&disk).unwrap(), new);
        }
    }
    assert!(results[0] > 0 && results[1] > 0, "{results:?}");
}

#[test]
fn wrong_additions_write_nothing() {
    let moved = |first, sectors| Partition {
        first,
        sectors,
        ..ADDED[0]
    };
    let full = [moved(24576, 1); MAX_PARTITIONS - 1];
    for partitions in [
        &[moved(2047, 1)][..],
        &[moved(6144, 0)],
        &[moved(6143, 2)],
        &[moved(6144, 2049)],
        &[moved(SECTORS - 34, 2)],
        &[moved(u64::MAX, 2)],
        &[ADDED[0], ADDED[0]],
        &full,
    ] {
        let mut disk = foreign_disk();
        let result = add_to(&mut disk, partitions, usize::MAX);
        assert_eq!(result, Err(Error::Layout));
        assert_eq!(disk, foreign_disk());
    }
    // La prima copia è danneggiata, oppure la tabella non è più quella mostrata all'utente.
    let disk = RefCell::new(foreign_disk());
    let mut expected = read_disk(&disk.borrow()).unwrap();
    disk.borrow_mut().get_mut(&1).unwrap()[57] ^= 1;
    for _ in 0..2 {
        let result = add(
            SECTORS,
            &expected,
            &ADDED,
            |position, target| {
                let disk = disk.borrow();
                *target = disk.get(&position).copied().unwrap_or([0; SECTOR]);
                Ok(())
            },
            |_, _| -> Result<(), Infallible> { panic!("scrittura") },
        );
        assert_eq!(result, Err(Error::Changed));
        disk.replace(foreign_disk());
        expected.partitions[1] = None;
    }
}

/// Cambia la lunghezza di una partizione e si ferma dopo `limit` scritture.
fn resize_in(disk: &mut Disk, index: usize, sectors: u64, limit: usize) -> Result<(), Error<()>> {
    let expected = read_disk(disk).unwrap();
    let disk = RefCell::new(disk);
    let mut count = 0;
    resize(
        SECTORS,
        &expected,
        index,
        sectors,
        |position, target| {
            let disk = disk.borrow();
            *target = disk.get(&position).copied().unwrap_or([0; SECTOR]);
            Ok(())
        },
        |position, source| {
            if count == limit {
                return Err(());
            }
            count += 1;
            disk.borrow_mut().insert(position, *source);
            Ok(())
        },
    )
}

#[test]
fn a_resized_partition_changes_only_its_end() {
    let old = read_disk(&foreign_disk()).unwrap();
    let index = old.partitions.iter().position(|slot| *slot == Some(BOOT));
    let index = index.unwrap();
    let mut new = old.clone();
    new.partitions[index].as_mut().unwrap().sectors = BOOT.sectors + 2048;
    let mut results = [0; 2];
    for limit in 0..=2 * (ENTRY_SECTORS as usize + 1) {
        let mut disk = foreign_disk();
        let result = resize_in(&mut disk, index, BOOT.sectors + 2048, limit);
        let is_complete = limit == 2 * (ENTRY_SECTORS as usize + 1);
        assert_eq!(result.is_ok(), is_complete);
        let table = read_disk(&disk).unwrap();
        let is_new = table.partitions == new.partitions;
        assert!(is_new || table.partitions == old.partitions, "{limit}");
        results[usize::from(is_new)] += 1;
        if is_complete {
            // Restano nome, attributi e ogni altra partizione.
            let mut entries = disk[&2];
            let end = index * ENTRY + 40;
            entries[end..end + 8].copy_from_slice(&foreign_disk()[&2][end..end + 8]);
            assert_eq!(entries, foreign_disk()[&2]);
            assert_eq!(disk[&2], disk[&(SECTORS - 33)]);
        }
    }
    assert!(results[0] > 0 && results[1] > 0, "{results:?}");
}

#[test]
fn wrong_lengths_write_nothing() {
    let table = read_disk(&foreign_disk()).unwrap();
    let index = table.partitions.iter().position(|slot| *slot == Some(BOOT));
    let index = index.unwrap();
    let to_next = DATA.first - BOOT.first;
    for (index, sectors) in [
        (index, 0),
        (index, to_next + 1),
        (index, SECTORS),
        (index, u64::MAX),
        (MAX_PARTITIONS - 1, 2048),
        (MAX_PARTITIONS, 2048),
    ] {
        let mut disk = foreign_disk();
        let result = resize_in(&mut disk, index, sectors, usize::MAX);
        assert_eq!(result, Err(Error::Layout), "{index}, {sectors}");
        assert_eq!(disk, foreign_disk());
    }
}

#[test]
fn small_disks_have_no_table() {
    for sectors in 0..40 {
        let result = read(sectors, |position, target: &mut Sector| {
            assert!(position < sectors);
            target.fill(0xff);
            Ok::<_, Infallible>(())
        });
        assert!(result.is_err());
    }
}

#[test]
fn identifiers_are_read_from_text() {
    let text = "0FC63DAF-8483-4772-8E79-3D69D8477DE4";
    assert_eq!(Guid::parse(text), Some(LINUX_DATA));
    assert_eq!(Guid::parse(&text.to_lowercase()), Some(LINUX_DATA));
    for wrong in [
        "",
        "0FC63DAF",
        "0FC63DAF-8483-4772-8E79-3D69D8477DE",
        "0FC63DAF-8483-4772-8E79-3D69D8477DE44",
        "0FC63DAF08483047720 8E7903D69D8477DE4",
        "0FC63DAF-8483-4772-8E79-3D69D8477DG4",
        "0FC63DAF-8483-4772-8E79-3D69D8477D\u{e8}",
    ] {
        assert_eq!(Guid::parse(wrong), None, "{wrong}");
    }
}

/// Ricostruisce la prima copia e si ferma dopo `limit` scritture.
fn restore_disk(disk: &mut Disk, limit: usize) -> Result<(), Error<()>> {
    let expected = read_disk(disk).unwrap();
    let disk = RefCell::new(disk);
    let mut count = 0;
    restore(
        SECTORS,
        &expected,
        |position, target| {
            let disk = disk.borrow();
            *target = disk.get(&position).copied().unwrap_or([0; SECTOR]);
            Ok(())
        },
        |position, source| {
            if count == limit {
                return Err(());
            }
            count += 1;
            disk.borrow_mut().insert(position, *source);
            Ok(())
        },
    )
}

#[test]
fn the_first_copy_is_restored() {
    let mut damaged = foreign_disk();
    damaged.remove(&1);
    damaged.insert(2, [7; SECTOR]);
    // Un programma di avvio, che resta.
    let mut record = [0; SECTOR];
    record[..446].fill(9);
    damaged.insert(0, record);

    let writes = ENTRY_SECTORS as usize + 2;
    for limit in 0..writes {
        let mut disk = damaged.clone();
        assert_eq!(restore_disk(&mut disk, limit), Err(Error::Disk(())));
        let table = read_disk(&disk).unwrap();
        assert_eq!(table.partitions[..2], [Some(BOOT), Some(DATA)]);
    }
    restore_disk(&mut damaged, writes).unwrap();
    expect(&read_disk(&damaged).unwrap(), false);
    // Come l'aveva scritta l'altro sistema.
    assert_eq!(damaged[&1], sector(HEADER));
    assert_eq!(damaged[&2], sector(ENTRIES));
    let record = damaged[&0];
    assert_eq!(record[..446], [9; 446]);
    assert_eq!(record[446..], protective_record(SECTORS)[446..]);
    // Non c'è più nulla da ricostruire.
    assert_eq!(restore_disk(&mut damaged, 0), Err(Error::Changed));
}

#[test]
fn a_leftover_copy_is_not_restored() {
    let mut disk = foreign_disk();
    disk.remove(&1);
    let mut record = protective_record(SECTORS);
    record[450] = 0x83;
    disk.insert(0, record);
    assert_eq!(restore_disk(&mut disk, 0), Err(Error::Unsupported));
}

/// Disco nel formato precedente, con le partizioni indicate: tipo, primo settore e lunghezza.
fn record(sectors: usize, entries: &[(u8, u32, u32)]) -> Vec<Sector> {
    let mut disk = vec![[0; SECTOR]; sectors];
    disk[0][440..444].copy_from_slice(&7_u32.to_le_bytes());
    disk[0][510..].copy_from_slice(&[0x55, 0xaa]);
    for (index, (kind, first, length)) in entries.iter().enumerate() {
        let entry = &mut disk[0][446 + 16 * index..][..16];
        entry[4] = *kind;
        entry[8..12].copy_from_slice(&first.to_le_bytes());
        entry[12..].copy_from_slice(&length.to_le_bytes());
    }
    disk
}

fn read_external(disk: &[Sector]) -> Result<Vec<Partition>, Error<()>> {
    let table = super::read_external(disk.len() as u64, |sector, data| {
        *data = *disk.get(sector as usize).ok_or(())?;
        Ok(())
    })?;
    Ok(table.partitions.into_iter().flatten().collect())
}

#[test]
fn external_disks_can_use_the_previous_format() {
    let mut disk = record(
        1000,
        &[
            (0x0c, 63, 100),
            (0, 0, 0),
            (0x83, 200, 800),
            (0x05, 163, 10),
        ],
    );
    disk[63][67..71].copy_from_slice(&9_u32.to_le_bytes());
    let partitions = read_external(&disk).unwrap();
    let places: Vec<_> = partitions.iter().map(|p| (p.first, p.sectors)).collect();
    assert_eq!(places, [(63, 100), (200, 800), (163, 10)]);
    assert_eq!(
        (partitions[0].kind, partitions[1].kind),
        (WINDOWS_DATA, LINUX_DATA)
    );
    assert!(![WINDOWS_DATA, LINUX_DATA].contains(&partitions[2].kind));
    assert_ne!(partitions[0].id, partitions[1].id);
    // Un disco formattato di nuovo è un altro.
    disk[63][67] = 10;
    assert_ne!(read_external(&disk).unwrap()[0].id, partitions[0].id);

    for entries in [
        &[(0x0c, 0, 100)][..],
        &[(0x0c, 63, 938)],
        &[(0x0c, u32::MAX, u32::MAX)],
        &[(0x0c, 63, 100), (0x0c, 162, 10)],
    ] {
        assert_eq!(read_external(&record(1000, entries)), Err(Error::Damaged));
    }
    disk[0][446] = 1;
    assert_eq!(read_external(&disk), Err(Error::Damaged));
}

#[test]
fn an_external_disk_can_have_no_partitions() {
    let mut disk = record(1000, &[(0x0c, 63, 100)]);
    disk[0][..3].copy_from_slice(&[0xeb, 0x3c, 0x90]);
    // Un programma di avvio comincia allo stesso modo.
    assert_eq!(read_external(&disk).unwrap()[0].first, 63);
    disk[0][11..14].copy_from_slice(&[0, 2, 8]);
    let whole = read_external(&disk).unwrap();
    assert_eq!(
        (whole.len(), whole[0].first, whole[0].sectors),
        (1, 0, 1000)
    );
    disk[0][3..14].copy_from_slice(b"EXFAT   \0\0\0");
    let whole = read_external(&disk).unwrap();
    assert_eq!(whole[0].sectors, 1000);
    disk[0][100] = 1;
    assert_ne!(read_external(&disk).unwrap()[0].id, whole[0].id);
    disk[0][3..14].copy_from_slice(b"NTFS    \0\x02\xf8");
    let whole = read_external(&disk).unwrap();
    assert_eq!(whole[0].kind, NTFS_DATA);
    for serial in [72, 79] {
        disk[0][serial] ^= 1;
        assert_ne!(read_external(&disk).unwrap()[0].id, whole[0].id);
    }

    assert_eq!(read_external(&vec![[0; SECTOR]; 1000]), Err(Error::Missing));
    assert_eq!(read_external(&record(1000, &[])), Err(Error::Missing));
    assert_eq!(read_external(&[]), Err(Error::Unsupported));
}

#[test]
fn partitions_are_removed_and_their_place_is_reused() {
    for block in [1, 8] {
        let size = Size {
            sectors: 1 << 17,
            block,
        };
        let new = |number: u128, first, sectors| Partition {
            kind: LINUX_DATA,
            id: Guid::new(number),
            first,
            sectors,
        };
        let old = [new(1, 2048, 4096), new(2, 8192, 2048), new(3, 20480, 2048)];
        let disk = RefCell::new(Disk::new());
        let load = |position, target: &mut Sector| {
            assert!(position < size.sectors);
            let disk = disk.borrow();
            *target = disk.get(&position).copied().unwrap_or([0; SECTOR]);
            Ok::<_, Infallible>(())
        };
        let store = |position, source: &Sector| {
            disk.borrow_mut().insert(position, *source);
            Ok::<_, Infallible>(())
        };
        create(size, DISK, &old, store).unwrap();
        let table = read(size, load).unwrap();
        change(size, &table, &[1], &[], load, store).unwrap();
        let table = read(size, load).unwrap();
        assert_eq!(table.partitions[..3], [Some(old[0]), None, Some(old[2])]);
        for removed in [&[1][..], &[MAX_PARTITIONS], &[0, 0]] {
            let refuse = |_, _: &Sector| -> Result<(), Infallible> { panic!("scrittura") };
            let result = change(size, &table, removed, &[], load, refuse);
            assert_eq!(result, Err(Error::Layout));
        }
        let added = [new(4, 6144, 8), new(5, 40960, 2048)];
        change(size, &table, &[2], &added, load, store).unwrap();
        for from_backup in [false, true] {
            let table = read(size, load).unwrap();
            assert_eq!(table.from_backup, from_backup);
            let found = [Some(old[0]), Some(added[0]), Some(added[1]), None];
            assert_eq!(table.partitions[..4], found);
            disk.borrow_mut().get_mut(&block.into()).unwrap()[57] ^= 1;
        }
    }
}

#[test]
fn free_areas_are_what_partitions_leave() {
    const UNITS: u64 = 9;
    let sectors = UNITS * ALIGNMENT;
    let mut table = Table {
        partitions: [None; MAX_PARTITIONS],
        from_backup: false,
    };
    // Ogni insieme di MiB occupati, da partizioni che ne toccano solo una parte.
    for used in 0..1_u64 << (UNITS - 2) {
        table.partitions.fill(None);
        for unit in (1..UNITS - 1).filter(|unit| used >> (unit - 1) & 1 == 1) {
            // Non in ordine.
            table.partitions[(UNITS - unit) as usize] = Some(Partition {
                kind: LINUX_DATA,
                id: Guid::new(unit.into()),
                first: unit * ALIGNMENT + unit,
                sectors: ALIGNMENT - 10,
            });
        }
        let mut free = 0;
        let mut previous = 0;
        for (first, length) in table.free_areas(sectors) {
            assert!(first > previous && length > 0);
            previous = first + length;
            for unit in first / ALIGNMENT..previous / ALIGNMENT {
                free |= 1 << (unit - 1);
            }
        }
        assert_eq!(free, !used & ((1 << (UNITS - 2)) - 1), "{used:b}");
    }
    for sectors in [0, 40, ALIGNMENT, 2 * ALIGNMENT] {
        table.partitions.fill(None);
        assert_eq!(table.free_areas(sectors).next(), None);
    }
}

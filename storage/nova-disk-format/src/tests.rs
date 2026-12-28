extern crate std;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{ErrorKind, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::process::Command;
use std::string::String;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{env, format, fs, process};

use nova_fat::FatFileSystem;
use nova_filesystem::Ext4FileSystem;
use nova_vfs::{FileSystem, Kind, Name};

use super::*;

const MIB: u64 = (1 << 20) / SECTOR as u64;
const SEED: Seed = [0xa7; 36];

/// Disco di cui si conservano solo i settori scritti, così può essere molto grande.
#[derive(Clone, Default)]
struct Memory {
    sectors: u64,
    data: BTreeMap<u64, [u8; SECTOR]>,
    is_read_only: bool,
    /// Settori scritti insieme, se più di uno.
    block: u32,
    /// Scritture ancora riuscite, se limitate.
    left: Option<u32>,
}

impl Memory {
    /// Il contenuto precedente non è mai zero.
    fn new(sectors: u64) -> Self {
        Self {
            sectors,
            block: 1,
            ..Self::default()
        }
    }
}

impl Disk for &mut Memory {
    fn sectors(&self) -> u64 {
        self.sectors
    }

    fn is_read_only(&self) -> bool {
        self.is_read_only
    }

    fn block(&self) -> u32 {
        self.block
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        for (sector, target) in (sector..).zip(target.as_chunks_mut().0) {
            *target = self.data.get(&sector).copied().unwrap_or([0xe5; SECTOR]);
        }
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        assert!(source.len().is_multiple_of(SECTOR));
        if let Some(left) = &mut self.left {
            *left = left.checked_sub(1).ok_or(DiskError)?;
        }
        for (sector, source) in (sector..).zip(source.as_chunks().0) {
            assert!(sector < self.sectors);
            self.data.insert(sector, *source);
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

fn table(disk: &mut Memory) -> Option<Partition> {
    let size = Size {
        sectors: disk.sectors,
        block: disk.block,
    };
    let mut disk = &mut *disk;
    let table = nova_partition::read_external(size, |sector, data| disk.read(sector, data));
    let table = table.ok()?;
    let mut partitions = table.partitions.into_iter().flatten();
    let partition = partitions.next();
    assert_eq!(partitions.next(), None);
    partition
}

/// Lo strumento di Linux, se è installato, non deve trovare nulla da correggere.
fn check(disk: &Memory, partition: Partition, program: &str, options: &[&str]) {
    // Le prove si svolgono insieme.
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let number = COUNT.fetch_add(1, Ordering::Relaxed);
    let path = env::temp_dir().join(format!("nova-formato-{}-{number}", process::id()));
    let path = Temporary(path);
    let mut file = File::create(&path.0).unwrap();
    file.set_len(partition.sectors * SECTOR as u64).unwrap();
    for (sector, data) in disk.data.range(partition.first..) {
        if *sector < partition.first + partition.sectors {
            let position = (sector - partition.first) * SECTOR as u64;
            file.seek(SeekFrom::Start(position)).unwrap();
            file.write_all(data).unwrap();
        }
    }
    drop(file);
    match Command::new(program).args(options).arg(&path.0).output() {
        Ok(output) => {
            let text = [output.stdout, output.stderr].concat();
            let text = String::from_utf8_lossy(&text).into_owned();
            assert!(output.status.success(), "{program}: {text}");
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => panic!("{program}: {error}"),
    }
}

struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn write_file(files: &mut impl FileSystem) {
    let name = Name::new("Perché no.txt".as_bytes()).unwrap();
    let file = files.create(files.root(), name, Kind::File).unwrap();
    files.write(file.node, 0, &[7; 100_000]).unwrap();
    assert!(files.create(files.root(), name, Kind::File).is_err());
    files.sync().unwrap();
}

#[test]
fn volumes_can_be_used_at_once() {
    // Da 16 MiB a 4 TiB, e un numero di settori qualsiasi.
    for sectors in [
        Format::ExFat.minimum(),
        64 * MIB + 7,
        300 * MIB,
        2048 * MIB,
        128 << 21,
        4 << 31,
    ] {
        let disk = &mut Memory::new(sectors);
        prepare(
            &mut &mut *disk,
            Format::ExFat,
            &Label::default(),
            &SEED,
            || 1,
        )
        .unwrap();
        let partition = table(disk).unwrap();
        assert_eq!((partition.kind, partition.first), (WINDOWS_DATA, MIB));
        assert!(partition.sectors.is_multiple_of(MIB) && partition.sectors > sectors - 3 * MIB);
        if sectors <= 128 << 21 {
            check(disk, partition, "fsck.exfat", &["-n"]);
        }
        let mut whole = &mut *disk;
        let area = &mut Area::new(&mut whole, partition);
        let mut files = FatFileSystem::mount_to_change(area, || 1).unwrap();
        let space = files.space();
        assert!(space.free > space.total * 9 / 10, "{space:?}");
        write_file(&mut files);
        // Anche le maiuscole accentate, che non sono in ASCII.
        let same = Name::new("PERCHÉ NO.TXT".as_bytes()).unwrap();
        assert!(files.find(files.root(), same).is_ok());
        files.unmount().unwrap();
        if sectors <= 2048 * MIB {
            check(disk, partition, "fsck.exfat", &["-n"]);
        }
    }
}

#[test]
fn volumes_keep_their_name() {
    let label = Label::new("Città 2026").unwrap();
    for (format, program, options) in [
        (Format::ExFat, "fsck.exfat", &["-n"][..]),
        (Format::Ext4, "e2fsck", &["-f", "-n"]),
    ] {
        let disk = &mut Memory::new(64 * MIB);
        prepare(&mut &mut *disk, format, &label, &SEED, || 1).unwrap();
        let partition = table(disk).unwrap();
        check(disk, partition, program, options);
        let mut whole = &mut *disk;
        let mut area = &mut Area::new(&mut whole, partition);
        match format {
            Format::ExFat => {
                assert_eq!(nova_fat::volume_name(&mut *area).unwrap(), label.as_str());
                let mut files = FatFileSystem::mount_to_change(area, || 1).unwrap();
                write_file(&mut files);
                files.unmount().unwrap();
            }
            Format::Ext4 => {
                let mut files = Ext4FileSystem::mount(&mut *area, || 1).unwrap();
                write_file(&mut files);
                files.unmount().unwrap();
                let name = nova_filesystem::volume_name(&mut area).unwrap().unwrap();
                assert!(name.starts_with(label.as_str().as_bytes()));
            }
        }
        check(disk, partition, program, options);
    }
}

#[test]
fn linux_volumes_can_be_used_at_once() {
    for sectors in [Format::Ext4.minimum(), 300 * MIB + 5] {
        let disk = &mut Memory::new(sectors);
        prepare(
            &mut &mut *disk,
            Format::Ext4,
            &Label::default(),
            &SEED,
            || 1,
        )
        .unwrap();
        let partition = table(disk).unwrap();
        assert_eq!(partition.kind, LINUX_DATA);
        let mut whole = &mut *disk;
        let area = &mut Area::new(&mut whole, partition);
        let mut files = Ext4FileSystem::mount(area, || 1).unwrap();
        write_file(&mut files);
        files.unmount().unwrap();
        check(disk, partition, "e2fsck", &["-f", "-n"]);
    }
}

/// Un disco con settori da 4096 byte li conta così anche nella tabella e nel volume.
#[test]
fn disks_with_large_sectors_can_be_prepared() {
    for sectors in [64 * MIB, 64 * MIB + 7, 2048 * MIB] {
        for format in [Format::ExFat, Format::Ext4] {
            let disk = &mut Memory {
                block: 8,
                ..Memory::new(sectors)
            };
            prepare(&mut &mut *disk, format, &Label::default(), &SEED, || 1).unwrap();
            assert_eq!(disk.data[&8][..8], *b"EFI PART");
            assert_eq!(disk.data[&8][40..48], 6_u64.to_le_bytes());
            let partition = table(disk).unwrap();
            assert_eq!(partition.first, MIB);
            let mut whole = &mut *disk;
            let area = &mut Area::new(&mut whole, partition);
            match format {
                Format::ExFat => {
                    let mut files = FatFileSystem::mount_to_change(area, || 1).unwrap();
                    write_file(&mut files);
                    files.unmount().unwrap();
                    assert_eq!(disk.data[&MIB][108], 12);
                    check(disk, partition, "fsck.exfat", &["-n"]);
                }
                Format::Ext4 => {
                    let mut files = Ext4FileSystem::mount(area, || 1).unwrap();
                    write_file(&mut files);
                    files.unmount().unwrap();
                    check(disk, partition, "e2fsck", &["-f", "-n"]);
                }
            }
        }
    }
}

#[test]
fn an_interrupted_disk_can_be_prepared_again() {
    let mut old = Memory::new(16 * MIB);
    prepare(&mut &mut old, Format::ExFat, &Label::default(), &SEED, || 1).unwrap();
    let mut other = SEED;
    other[20] = 1;
    let mut disk = old.clone();
    for count in 0.. {
        disk.data.clone_from(&old.data);
        disk.left = Some(count);
        let result = prepare(
            &mut &mut disk,
            Format::ExFat,
            &Label::default(),
            &other,
            || 1,
        );
        disk.left = None;
        if result.is_ok() {
            assert!(count > 80, "la tabella richiede più scritture");
            break;
        }
        assert_eq!(result, Err(Error::Device));
        // Dopo le prime tre scritture, che cancellano le vecchie tabelle, non si vede più il volume precedente, né uno
        // incompleto.
        let id = table(&mut disk).map(|partition| partition.id);
        if count >= 3 {
            assert!(id.is_none() || id == Some(guid(&other, 16)), "{count}");
        }
    }
}

#[test]
fn unsuitable_disks_do_not_change() {
    let mut protected = Memory::new(64 * MIB);
    protected.is_read_only = true;
    for (mut disk, error) in [
        (protected, Error::ReadOnly),
        (Memory::new(0), Error::Unsupported),
        (Memory::new(16 * MIB - 1), Error::Unsupported),
    ] {
        for format in [Format::ExFat, Format::Ext4] {
            let result = prepare(&mut &mut disk, format, &Label::default(), &SEED, || 1);
            assert_eq!(result, Err(error));
            assert!(disk.data.is_empty());
        }
    }
}

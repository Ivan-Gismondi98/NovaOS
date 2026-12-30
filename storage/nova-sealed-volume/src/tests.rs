extern crate std;

use alloc::string::ToString;
use alloc::vec::Vec;
use core::cell::Cell;

use super::*;

const BLOCKS: usize = 20;

struct Memory {
    data: Vec<u8>,
    reads: usize,
}

impl Disk for Memory {
    fn sectors(&self) -> u64 {
        (self.data.len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let start = sector as usize * SECTOR;
        let data = self.data.get(start..start + target.len());
        target.copy_from_slice(data.ok_or(DiskError)?);
        self.reads += 1;
        Ok(())
    }

    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), DiskError> {
        panic!("nulla deve scrivere sul volume");
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

std::thread_local! {
    static FOUND: Cell<Option<Altered>> = const { Cell::new(None) };
}

fn report(altered: Altered) {
    FOUND.set(Some(altered));
}

/// Un volume con un contenuto diverso in ogni settore.
fn volume() -> (Vec<u8>, Seal) {
    let mut data: Vec<u8> = (0..BLOCKS * BLOCK)
        .map(|index| (index / SECTOR * 7 + index % SECTOR) as u8)
        .collect();
    let seal = seal(&mut data).unwrap();
    (data, seal)
}

fn open(data: Vec<u8>, seal: &Seal) -> Result<SealedDisk<Memory>, DiskError> {
    SealedDisk::new(Memory { data, reads: 0 }, seal, report)
}

#[test]
fn an_intact_volume_reads_as_it_is() {
    let (data, seal) = volume();
    let mut disk = open(data.clone(), &seal).unwrap();
    assert_eq!(disk.sectors(), (BLOCKS as u64 - 1) * BLOCK_SECTORS);
    assert!(disk.is_read_only());
    // A cavallo di più blocchi, compreso l'ultimo.
    for (sector, sectors) in [(0, 1), (127, 2), (1, 700), (disk.sectors() - 3, 3)] {
        let mut target = vec![0; sectors * SECTOR];
        disk.read(sector, &mut target).unwrap();
        assert!(target == data[sector as usize * SECTOR..][..target.len()]);
    }
    assert_eq!(FOUND.get(), None);
}

#[test]
fn the_list_is_not_part_of_the_content() {
    let (data, seal) = volume();
    let mut disk = open(data, &seal).unwrap();
    let end = disk.sectors();
    for (sector, length) in [
        (end, SECTOR),
        (end - 1, 2 * SECTOR),
        (u64::MAX, SECTOR),
        (0, 1),
    ] {
        assert_eq!(disk.read(sector, &mut vec![0; length]), Err(DiskError));
    }
    assert_eq!(disk.write(0, &[0; SECTOR]), Err(DiskError));
}

#[test]
fn only_the_altered_block_is_refused() {
    let (data, seal) = volume();
    for position in [3 * BLOCK, 3 * BLOCK + 40_000, 4 * BLOCK - 1] {
        let mut data = data.clone();
        data[position] ^= 1;
        let mut disk = open(data, &seal).unwrap();
        let mut target = [0; SECTOR];
        FOUND.set(None);
        disk.read(3 * BLOCK_SECTORS - 1, &mut target).unwrap();
        disk.read(4 * BLOCK_SECTORS, &mut target).unwrap();
        assert_eq!(FOUND.get(), None);
        // Anche se il settore richiesto è un altro, e anche la seconda volta.
        for _ in 0..2 {
            FOUND.set(None);
            let result = disk.read(3 * BLOCK_SECTORS + 5, &mut target);
            assert_eq!(result, Err(DiskError));
            assert_eq!(FOUND.get(), Some(Altered::Block(3)));
        }
    }
}

#[test]
fn an_altered_list_is_refused() {
    let (data, seal) = volume();
    let list = (BLOCKS - 1) * BLOCK;
    for position in [list, list + 100, list + (BLOCKS - 1) * HASH - 1] {
        let mut data = data.clone();
        data[position] ^= 0x80;
        FOUND.set(None);
        assert!(open(data, &seal).is_err());
        assert_eq!(FOUND.get(), Some(Altered::List));
    }
    // Contenuto ed elenco coerenti, ma di un altro volume.
    let mut other = vec![1; BLOCKS * BLOCK];
    super::seal(&mut other).unwrap();
    assert!(open(other, &seal).is_err());
    // Volume troncato.
    assert!(open(data[..list].to_vec(), &seal).is_err());
}

#[test]
fn recent_blocks_are_read_once() {
    let (data, seal) = volume();
    let mut disk = open(data, &seal).unwrap();
    let mut target = [0; SECTOR];
    let mut read = |disk: &mut SealedDisk<Memory>, block: u64| {
        disk.read(block * BLOCK_SECTORS, &mut target).unwrap();
        disk.disk.reads
    };
    let first = read(&mut disk, 0);
    assert_eq!(read(&mut disk, 0), first);
    for block in 1..KEPT as u64 {
        read(&mut disk, block);
        read(&mut disk, 0);
    }
    // Il più vecchio è l'1, non lo 0, appena usato.
    let before = read(&mut disk, KEPT as u64);
    assert_eq!(read(&mut disk, 0), before);
    assert_eq!(read(&mut disk, 1), before + 1);
    assert_eq!(disk.kept.len(), KEPT);
}

#[test]
fn a_seal_survives_text_and_bytes() {
    let (_, seal) = volume();
    let text = seal.to_string();
    assert_eq!(Seal::parse(&text), Some(seal));
    assert_eq!(Seal::decode(&seal.encode()), Some(seal));
    for wrong in [
        "",
        "19",
        "da-calcolare",
        &text[..text.len() - 1],
        &text.replace("19:", "0:"),
        &text.replace("19:", "65537:"),
        &text.replace("19:", "19:+"),
    ] {
        assert_eq!(Seal::parse(wrong), None, "{wrong}");
    }
    assert_eq!(Seal::decode(&[1; Seal::LENGTH - 1]), None);
    assert_eq!(Seal::decode(&[0; Seal::LENGTH]), None);
}

#[test]
fn lengths_leave_room_for_the_list() {
    let block = BLOCK as u64;
    assert_eq!(content_length(2 * block), Some(block));
    assert_eq!(content_length(2049 * block), Some(2047 * block));
    assert_eq!(content_length(1024 * block), Some(1023 * block));
    for wrong in [0, block, 2 * block + 1, 1 << 40] {
        assert_eq!(content_length(wrong), None);
    }
}

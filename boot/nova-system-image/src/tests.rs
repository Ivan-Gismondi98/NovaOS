use std::vec;

use nova_boot_slots::{COPIES, Sector, Slot, State};
use nova_partition::Guid;

use super::*;

extern crate std;

/// Disco simulato, che si interrompe dopo `left` scritture.
#[derive(Clone)]
struct Disk {
    state: [Sector; 2],
    parts: [Vec<u8>; 2],
    left: usize,
    /// Le scritture sembrano riuscite, ma non cambiano nulla.
    is_faulty: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct Interrupted;

impl Disk {
    fn new() -> Self {
        let id = Guid::new;
        let partitions = [(id(1), id(2)), (id(3), id(4))];
        let mut state = State::new(partitions, [1, 0, 0], id(5));
        let mut disk = Self {
            state: [[0; _]; 2],
            // Resti di una versione precedente.
            parts: [vec![7; 3 * BLOCK], vec![7; 2 * BLOCK]],
            left: usize::MAX,
            is_faulty: false,
        };
        disk.save(&mut state);
        disk
    }

    fn save(&mut self, state: &mut State) {
        let (sector, data) = state.next_copy();
        self.write_state(sector, &data).unwrap();
    }

    fn count(&mut self) -> Result<(), Interrupted> {
        self.left = self.left.checked_sub(1).ok_or(Interrupted)?;
        Ok(())
    }
}

fn copy(sector: u64) -> usize {
    COPIES.iter().position(|copy| *copy == sector).unwrap()
}

impl Target for Disk {
    type Error = Interrupted;

    fn read_state(&mut self, sector: u64, data: &mut Sector) -> Result<(), Interrupted> {
        *data = self.state[copy(sector)];
        Ok(())
    }

    fn write_state(&mut self, sector: u64, data: &Sector) -> Result<(), Interrupted> {
        self.count()?;
        self.state[copy(sector)] = *data;
        Ok(())
    }

    fn blocks(&self, part: usize) -> u32 {
        (self.parts[part].len() / BLOCK) as u32
    }

    fn read(&mut self, part: usize, block: u32, data: &mut [u8]) -> Result<(), Interrupted> {
        let start = block as usize * BLOCK;
        data.copy_from_slice(&self.parts[part][start..start + data.len()]);
        Ok(())
    }

    fn write(&mut self, part: usize, block: u32, data: &[u8]) -> Result<(), Interrupted> {
        self.count()?;
        if !self.is_faulty {
            let start = block as usize * BLOCK;
            self.parts[part][start..start + data.len()].copy_from_slice(data);
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Interrupted> {
        self.count()
    }
}

fn key() -> SecretKey {
    SecretKey::new(&[1; 32])
}

/// Contenuto con blocchi vuoti all'inizio e in mezzo, e parti di lunghezza qualsiasi.
fn parts() -> [Vec<u8>; 2] {
    let mut boot = vec![0; 2 * BLOCK + 100];
    boot[BLOCK + 5] = 1;
    boot[2 * BLOCK + 99] = 2;
    let mut volume = vec![0; BLOCK + 1];
    volume[BLOCK] = 3;
    [boot, volume]
}

fn image(version: Version) -> Vec<u8> {
    let [boot, volume] = parts();
    build(version, Processor::X86_64, [&boot, &volume], &key()).unwrap()
}

fn split(image: &[u8]) -> (&[u8], &[u8]) {
    let length = head_length(image.first_chunk().unwrap()).unwrap();
    image.split_at(length)
}

fn install(disk: Disk, image: &[u8]) -> (Disk, Result<Version, Error<Interrupted>>) {
    let mut updater = Updater::new(disk, key().public(), Processor::X86_64);
    let (head, content) = split(image);
    let result = updater
        .begin(head)
        .and_then(|_| {
            content
                .chunks(700_000)
                .try_for_each(|data| updater.receive(data))
        })
        .and_then(|()| updater.commit());
    (updater.target, result)
}

fn state(disk: &mut Disk) -> State {
    State::read(|sector, data: &mut Sector| disk.read_state(sector, data)).unwrap()
}

#[test]
fn a_complete_image_is_tried_at_the_next_start() {
    let (mut disk, result) = install(Disk::new(), &image([1, 1, 0]));
    assert_eq!(result, Ok([1, 1, 0]));
    for (found, expected) in disk.parts.iter().zip(parts()) {
        let (start, rest) = found.split_at(expected.len());
        assert!(start == expected);
        let padding = expected.len().next_multiple_of(BLOCK) - expected.len();
        assert!(rest[..padding].iter().all(|byte| *byte == 0));
    }
    let mut state = state(&mut disk);
    assert_eq!(state.system(Slot::B).version, [1, 1, 0]);
    assert_eq!(state.choose(), Slot::B);
    // Durante la prova non se ne può installare un'altra.
    disk.save(&mut state);
    let (_, result) = install(disk, &image([1, 2, 0]));
    assert_eq!(result, Err(Error::Refused(Refusal::Trial)));
}

#[test]
fn an_interruption_never_starts_a_partial_version() {
    let data = image([1, 1, 0]);
    for left in 0.. {
        let mut disk = Disk::new();
        disk.left = left;
        let (mut disk, result) = install(disk, &data);
        let mut found = state(&mut disk);
        let expected = if result.is_ok() { Slot::B } else { Slot::A };
        assert_eq!(found.choose(), expected, "{left}");
        if result.is_ok() {
            break;
        }
        assert_eq!(result, Err(Error::Target(Interrupted)));
        // Si può ricominciare.
        disk.left = usize::MAX;
        assert!(install(disk, &data).1.is_ok(), "{left}");
    }
}

#[test]
fn altered_or_unsuitable_images_are_refused() {
    let refused = |disk, data: &[u8]| {
        let (mut disk, result) = install(disk, data);
        assert_eq!(state(&mut disk).choose(), Slot::A);
        match result {
            Err(Error::Refused(refusal)) => refusal,
            other => panic!("rifiuto atteso: {other:?}"),
        }
    };
    for version in [[1, 0, 0], [0, 9, 9]] {
        let refusal = refused(Disk::new(), &image(version));
        assert_eq!(refusal, Refusal::Older([1, 0, 0]));
    }
    let good = image([1, 1, 0]);
    let mut altered = good.clone();
    *altered.last_mut().unwrap() ^= 1;
    assert_eq!(refused(Disk::new(), &altered), Refusal::Content);
    let mut long = good.clone();
    long.push(0);
    assert_eq!(refused(Disk::new(), &long), Refusal::Content);
    assert_eq!(
        refused(Disk::new(), &good[..good.len() - 1]),
        Refusal::Order
    );
    let mut faulty = Disk::new();
    faulty.is_faulty = true;
    assert_eq!(refused(faulty, &good), Refusal::Content);
    let mut small = Disk::new();
    small.parts[1].truncate(BLOCK);
    assert_eq!(refused(small, &good), Refusal::Size);
    let [boot, volume] = parts();
    let foreign = build([2, 0, 0], Processor::Arm64, [&boot, &volume], &key()).unwrap();
    let processor = Refusal::Processor(Processor::Arm64);
    assert_eq!(refused(Disk::new(), &foreign), processor);

    let (head, _) = split(&good);
    let key = key().public();
    assert_eq!(Image::parse(head, &key).unwrap().content_length(), 3 << 20);
    for at in 0..head.len() {
        let mut altered = head.to_vec();
        altered[at] ^= 1;
        assert!(Image::parse(&altered, &key).is_err(), "{at}");
        assert!(Image::parse(&head[..at], &key).is_err(), "{at}");
    }
    let stranger = SecretKey::new(&[2; 32]).public();
    assert_eq!(Image::parse(head, &stranger), Err(ImageError::Signature));
    assert_eq!(
        build(
            [1, 0, 0],
            Processor::X86_64,
            [&[1], &[]],
            &SecretKey::new(&[1; 32])
        ),
        Err(ImageError::Format)
    );
}

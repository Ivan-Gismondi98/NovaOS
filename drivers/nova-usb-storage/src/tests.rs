use super::*;

#[test]
fn commands_follow_the_specification() {
    let data = Command::transfer(false, 0x0102_0304, 0x80, 0x80 * 512).encode(7);
    assert_eq!(&data[..4], b"USBC");
    assert_eq!(data[4..8], [7, 0, 0, 0]);
    assert_eq!(data[8..12], [0, 0, 1, 0]);
    assert_eq!(data[12..15], [0x80, 0, 10]);
    assert_eq!(data[15..25], [0x28, 0, 1, 2, 3, 4, 0, 0, 0x80, 0]);
    assert_eq!(data[25..], [0; 6]);

    let write = Command::transfer(true, 5, 1, 512);
    assert!(!write.is_read());
    assert_eq!(write.encode(0)[12], 0);
    assert_eq!(write.encode(0)[15], 0x2a);
}

#[test]
fn distant_sectors_need_the_long_form() {
    let last = u64::from(u32::MAX);
    for (sector, code) in [(last - 1, 0x28), (last, 0x88), (last + 1, 0x88)] {
        assert_eq!(Command::transfer(false, sector, 1, 512).encode(0)[15], code);
    }
    let data = Command::transfer(true, 1 << 33, 3, 3 * 512).encode(0);
    assert_eq!(
        data[14..],
        [16, 0x8a, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0]
    );
}

#[test]
fn only_the_expected_status_is_accepted() {
    let mut data = *b"USBS\x07\0\0\0\x02\0\0\0\0";
    assert_eq!(Status::read(&data, 7, 2), Some(Status::Done { left: 2 }));
    // Altro comando, più dati di quelli chiesti, risposta corta o lunga.
    assert_eq!(Status::read(&data, 8, 2), None);
    assert_eq!(Status::read(&data, 7, 1), None);
    assert_eq!(Status::read(&data[..12], 7, 2), None);
    assert_eq!(Status::read(&[0; 14], 0, 0), None);
    data[12] = 1;
    assert_eq!(Status::read(&data, 7, 2), Some(Status::Failed));
    data[12] = 2;
    assert_eq!(Status::read(&data, 7, 2), None);
    (data[12], data[0]) = (0, 0);
    assert_eq!(Status::read(&data, 7, 2), None);
}

#[test]
fn capacity_counts_known_sectors() {
    let read = |last: u32, size: u32| {
        let mut data = [0; 8];
        data[..4].copy_from_slice(&last.to_be_bytes());
        data[4..].copy_from_slice(&size.to_be_bytes());
        Capacity::read(&data)
    };
    assert_eq!(read(99, 512), Capacity::Sectors(100, 512));
    assert_eq!(read(99, 4096), Capacity::Sectors(100, 4096));
    assert_eq!(read(99, 2048), Capacity::Unsupported);
    assert_eq!(read(u32::MAX, 512), Capacity::Large);
    assert_eq!(Capacity::read(&[0; 7]), Capacity::Unsupported);

    let large = |last: u64| {
        let mut data = [0; 32];
        data[..8].copy_from_slice(&last.to_be_bytes());
        data[8..12].copy_from_slice(&512_u32.to_be_bytes());
        Capacity::read_large(&data)
    };
    assert_eq!(large(1 << 33), Capacity::Sectors((1 << 33) + 1, 512));
    assert_eq!(large(u64::MAX), Capacity::Unsupported);
    assert_eq!(Capacity::read_large(&[0; 11]), Capacity::Unsupported);
}

#[test]
fn errors_have_a_reason() {
    let sense = |key, code| {
        let mut data = [0; 18];
        (data[2], data[12]) = (key, code);
        Sense::read(&data)
    };
    assert_eq!(sense(2, 0x3a), Sense::Empty);
    assert_eq!(sense(2, 0x04), Sense::NotReady);
    assert_eq!(sense(6, 0x28), Sense::Changed);
    assert_eq!(sense(6, 0x29), Sense::Attention);
    assert_eq!(sense(5, 0x20), Sense::Unknown);
    assert_eq!(sense(3, 0x11), Sense::Failed);
    assert_eq!(Sense::read(&[]), Sense::Failed);
    assert!(is_disk(&[0; 36]) && !is_disk(&[5]) && !is_disk(&[0x20]) && !is_disk(&[]));
    assert!(is_protected(&[0, 0, 0x80]) && !is_protected(&[0, 0, 0x10]) && !is_protected(&[0]));
}

extern crate std;
use std::vec::Vec;

use super::*;

const HEADERS: usize = 64;
const TEXT: usize = 0x1000;
const DATA: usize = 0x2000;

struct Header {
    kind: u32,
    flags: u32,
    offset: u64,
    address: u64,
    file_size: u64,
    memory_size: u64,
}

/// Programma valido: codice, dati con una correzione e sezione dinamica.
fn headers() -> Vec<Header> {
    let header = |kind, flags, offset: usize, file_size, memory_size| Header {
        kind,
        flags,
        offset: offset as u64,
        address: offset as u64 - 0x1000,
        file_size,
        memory_size,
    };
    Vec::from([
        header(1, 5, TEXT, 0x100, 0x100),
        header(1, 6, DATA, 0x200, 0x1800),
        header(2, 6, DATA, 0x40, 0x40),
    ])
}

fn file(headers: &[Header]) -> Vec<u8> {
    let mut file = std::vec![0; 0x2200];
    file[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    put(&mut file, 16, &3_u16.to_le_bytes());
    put(&mut file, 18, &62_u16.to_le_bytes());
    put_u64(&mut file, 24, 0x10);
    put_u64(&mut file, 32, HEADERS as u64);
    put(&mut file, 54, &56_u16.to_le_bytes());
    put(
        &mut file,
        56,
        &u16::try_from(headers.len()).unwrap().to_le_bytes(),
    );
    for (index, header) in headers.iter().enumerate() {
        let base = HEADERS + index * PROGRAM_HEADER;
        put(&mut file, base, &header.kind.to_le_bytes());
        put(&mut file, base + 4, &header.flags.to_le_bytes());
        put_u64(&mut file, base + 8, header.offset);
        put_u64(&mut file, base + 16, header.address);
        put_u64(&mut file, base + 32, header.file_size);
        put_u64(&mut file, base + 40, header.memory_size);
    }
    // Sezione dinamica: tabella a 0x1080, 24 byte.
    for (index, value) in [7, 0x1080, 8, 24, 9, 24].into_iter().enumerate() {
        put_u64(&mut file, DATA + index * 8, value);
    }
    for (index, value) in [0x1100, 8, 0x20].into_iter().enumerate() {
        put_u64(&mut file, DATA + 0x80 + index * 8, value);
    }
    file
}

fn put(file: &mut [u8], offset: usize, bytes: &[u8]) {
    file[offset..offset + bytes.len()].copy_from_slice(bytes);
}

fn put_u64(file: &mut [u8], offset: usize, value: u64) {
    put(file, offset, &value.to_le_bytes());
}

fn error(edit: impl FnOnce(&mut Vec<Header>)) -> ElfError {
    let mut headers = headers();
    edit(&mut headers);
    Program::parse(&file(&headers)).unwrap_err()
}

fn error_in_file(edit: impl FnOnce(&mut Vec<u8>)) -> ElfError {
    let mut file = file(&headers());
    edit(&mut file);
    Program::parse(&file).unwrap_err()
}

#[test]
fn valid_program_is_described() {
    let file = file(&headers());
    let program = Program::parse(&file).unwrap();
    assert_eq!((program.entry, program.size), (0x10, 0x3000));
    let segments: Vec<_> = program
        .segments()
        .map(|segment| (segment.address, segment.data.len(), segment.size))
        .collect();
    assert_eq!(segments, [(0, 0x100, 0x1000), (0x1000, 0x200, 0x2000)]);
    assert_eq!(program.relocations().collect::<Vec<_>>(), [(0x1100, 0x20)]);
}

#[test]
fn other_formats_are_rejected() {
    assert_eq!(Program::parse(b"").unwrap_err(), ElfError::Format);
    for (offset, value) in [(0, 0), (4, 1), (5, 2), (16, 2), (18, 3), (54, 32)] {
        assert_eq!(error_in_file(|file| file[offset] = value), ElfError::Format);
    }
    assert_eq!(error(|headers| headers[2].kind = 3), ElfError::Format);
}

#[test]
fn ranges_outside_the_file_are_rejected() {
    for value in [0x2201, u64::MAX] {
        assert_eq!(
            error(|headers| headers[0].offset = value),
            ElfError::Truncated
        );
        assert_eq!(
            error_in_file(|file| put_u64(file, 32, value)),
            ElfError::Truncated
        );
    }
    assert_eq!(
        error_in_file(|file| file.truncate(0x2100)),
        ElfError::Truncated
    );
    // Ogni troncamento deve produrre un errore, mai un panic.
    let complete = file(&headers());
    for length in 0..complete.len() {
        assert!(Program::parse(&complete[..length]).is_err());
    }
}

#[test]
fn dangerous_segments_are_rejected() {
    assert_eq!(error(|headers| headers[1].flags = 7), ElfError::Permissions);
    assert_eq!(
        error(|headers| headers[1].address = 0),
        ElfError::Segments,
        "sovrapposti"
    );
    assert_eq!(
        error(|headers| headers[1].address = 0x1001),
        ElfError::Segments
    );
    assert_eq!(
        error(|headers| headers[1].memory_size = 0x10),
        ElfError::Segments
    );
    for size in [MAX_SIZE, u64::MAX] {
        assert_eq!(
            error(|headers| headers[1].memory_size = size),
            ElfError::Segments
        );
    }
    for entry in [0x1000, 0x5000, u64::MAX] {
        assert_eq!(
            error_in_file(|file| put_u64(file, 24, entry)),
            ElfError::Entry
        );
    }
}

#[test]
fn unexpected_relocations_are_rejected() {
    const TABLE: usize = DATA + 0x80;
    for (offset, value) in [
        (TABLE, 0x2ff9),
        (TABLE, u64::MAX),
        (TABLE + 8, 7),
        (DATA + 8, 0x9000),
        (DATA + 24, 23),
        (DATA + 40, 16),
        (DATA + 32, 1),
    ] {
        assert_eq!(
            error_in_file(|file| put_u64(file, offset, value)),
            ElfError::Relocation,
            "{offset:#x}"
        );
    }
}

/// Un programma collocato più in alto dal linker dà gli stessi risultati.
#[test]
fn the_linked_base_is_removed() {
    const BASE: u64 = 0xffff_ffff_8000_0000;
    let mut headers = headers();
    for header in &mut headers {
        header.address += BASE;
    }
    let mut moved = file(&headers);
    for offset in [24, DATA + 8, DATA + 0x80, DATA + 0x90] {
        let value = read_u64(&moved, offset).unwrap();
        put_u64(&mut moved, offset, value + BASE);
    }
    let program = Program::parse_linked_at(&moved, BASE).unwrap();
    let original = file(&self::headers());
    let original = Program::parse(&original).unwrap();
    assert_eq!(
        (program.entry, program.size),
        (original.entry, original.size)
    );
    assert!(program.relocations().eq(original.relocations()));
    // Il contenuto cambia, perché comprende gli indirizzi.
    let place = |segment: &Segment<'_>| (segment.address, segment.size, segment.data.len());
    assert!(
        program
            .segments()
            .map(place)
            .eq(original.segments().map(place))
    );
    assert_eq!(Program::parse(&moved).unwrap_err(), ElfError::Segments);
    let above = Program::parse_linked_at(&moved, BASE + 0x1000);
    assert_eq!(above.unwrap_err(), ElfError::Segments);
}

#[test]
fn a_program_for_another_processor_is_accepted_only_on_request() {
    let mut file = file(&headers());
    put(&mut file, 18, &183_u16.to_le_bytes());
    assert_eq!(
        Program::parse_for(&file, 0, Machine::X86_64).unwrap_err(),
        ElfError::Format
    );
    // Anche le correzioni degli indirizzi hanno un numero diverso.
    assert_eq!(
        Program::parse_for(&file, 0, Machine::Arm64).unwrap_err(),
        ElfError::Relocation
    );
    put_u64(&mut file, DATA + 0x88, 1027);
    assert!(Program::parse_for(&file, 0, Machine::Arm64).is_ok());
}

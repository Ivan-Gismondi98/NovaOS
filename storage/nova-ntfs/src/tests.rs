//! Il volume di prova è stato creato su Linux con gli strumenti `ntfs-3g`: vedi `tools/nova-ntfs-image`.

extern crate std;

use std::collections::BTreeSet;
use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

use nova_ntfs_image::{NAMES, TEXT, build, compressed, divided, large};
use nova_vfs::DiskError;

use super::*;
use record::Coding;

/// Disco in memoria. Conta i settori letti, per scoprire chi non si ferma.
struct Image {
    data: Vec<u8>,
    reads: u64,
}

impl Disk for &mut Image {
    fn sectors(&self) -> u64 {
        (self.data.len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        true
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.reads += (target.len() / SECTOR) as u64;
        let start = usize::try_from(sector).map_err(|_| DiskError)? * SECTOR;
        let source = self.data.get(start..start + target.len());
        target.copy_from_slice(source.ok_or(DiskError)?);
        Ok(())
    }

    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), DiskError> {
        panic!("scrittura su un filesystem in sola lettura");
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

type Files<'a> = NtfsFileSystem<&'a mut Image>;

fn image() -> Image {
    Image {
        data: build().unwrap(),
        reads: 0,
    }
}

fn find(files: &mut Files<'_>, path: &str) -> Result<Info, Error> {
    let mut info = files.info(files.root())?;
    for name in path.split('/').filter(|name| !name.is_empty()) {
        info = files.find(info.node, Name::new(name.as_bytes())?)?;
    }
    Ok(info)
}

fn read(files: &mut Files<'_>, path: &str) -> Result<Vec<u8>, Error> {
    let info = find(files, path)?;
    let mut data = vec![1; info.length as usize + 10];
    let length = files.read(info.node, 0, &mut data)?;
    data.truncate(length);
    Ok(data)
}

fn list(files: &mut Files<'_>, path: &str) -> Result<Vec<(String, Node, Kind)>, Error> {
    let directory = find(files, path)?.node;
    let mut found = Vec::new();
    let mut add = |name: Name<'_>, node, kind| {
        let name = String::from_utf8(name.bytes().into()).unwrap();
        found.push((name, node, kind));
        true
    };
    files.list(directory, Position::Start, &mut add)?;
    Ok(found)
}

#[test]
fn every_kind_of_content_is_read() {
    let mut image = image();
    let mut files = NtfsFileSystem::mount(&mut image).unwrap();
    assert_eq!(
        read(&mut files, "Relazione finale.txt").unwrap(),
        TEXT.as_bytes()
    );
    assert!(read(&mut files, "Vacanze al mare/foto.raw").unwrap() == large());
    assert!(read(&mut files, "Vacanze al mare/copia.raw").unwrap() == large());
    assert!(read(&mut files, "Compressi/testo.txt").unwrap() == compressed());
    assert!(read(&mut files, "diviso.raw").unwrap() == divided());
    assert_eq!(read(&mut files, "Perché è così 日本 🎵.txt").unwrap(), b"");
}

/// I casi più difficili del formato sono davvero presenti nel volume.
#[test]
fn the_volume_contains_the_difficult_cases() {
    let mut image = image();
    let mut files = NtfsFileSystem::mount(&mut image).unwrap();
    let extents = |files: &mut Files<'_>, path: &str| {
        let node = find(files, path).unwrap().node;
        match &files.element(node).unwrap().body {
            Body::File(Content::Outside(extents)) => extents.clone(),
            _ => panic!("contenuto dentro la descrizione"),
        }
    };
    assert!(extents(&mut files, "Vacanze al mare/copia.raw").runs.len() > 5);
    assert_eq!(
        extents(&mut files, "Compressi/testo.txt").coding,
        Coding::Compressed
    );
    assert!(extents(&mut files, "diviso.raw").runs.len() > 900);
    for path in ["diviso.raw", "Molti nomi/Nome numero 000.txt"] {
        let node = find(&mut files, path).unwrap().node;
        let record = files.record(number(node)).unwrap();
        assert!(record.find(LIST, &[]).unwrap().is_some(), "{path}");
    }
}

#[test]
fn parts_of_files_match_the_whole() {
    let mut image = image();
    let mut files = NtfsFileSystem::mount(&mut image).unwrap();
    for (path, expected) in [
        ("Vacanze al mare/copia.raw", large()),
        ("Compressi/testo.txt", compressed()),
        ("diviso.raw", divided()),
        ("Relazione finale.txt", TEXT.into()),
    ] {
        let node = find(&mut files, path).unwrap().node;
        for step in [1, 511, 4096, 65536, 70_001] {
            let mut position = 0;
            // Con i passi piccoli ne bastano alcuni.
            for _ in 0..100 {
                let mut data = vec![1; step];
                let length = files.read(node, position as u64, &mut data).unwrap();
                let end = expected.len().min(position + step);
                assert!(
                    data[..length] == expected[position..end],
                    "{path} {position}"
                );
                position = (position + step * 7 / 3 + 1).min(expected.len());
            }
        }
        for position in [expected.len() as u64, u64::MAX] {
            assert_eq!(files.read(node, position, &mut [0; 8]), Ok(0));
        }
    }
}

#[test]
fn directories_are_listed_from_any_point() {
    let mut image = image();
    let mut files = NtfsFileSystem::mount(&mut image).unwrap();
    let root = list(&mut files, "").unwrap();
    let names: BTreeSet<_> = root
        .iter()
        .map(|(name, _, kind)| (&name[..], *kind as u8))
        .collect();
    let long = "日".repeat(85);
    let expected = [
        ("Compressi", Kind::Directory),
        ("MAIUSCOLE", Kind::File),
        ("Maiuscole", Kind::File),
        ("Molti nomi", Kind::Directory),
        ("Perché è così 日本 🎵.txt", Kind::File),
        ("Relazione finale.txt", Kind::File),
        ("Vacanze al mare", Kind::Directory),
        ("collegamento", Kind::File),
        ("diviso.raw", Kind::File),
        (&long, Kind::File),
    ];
    assert_eq!(
        names,
        expected.map(|(name, kind)| (name, kind as u8)).into()
    );
    assert_eq!(root.len(), expected.len());

    let many = list(&mut files, "Molti nomi").unwrap();
    assert_eq!(many.len(), NAMES as usize);
    let directory = find(&mut files, "Molti nomi").unwrap().node;
    let mut position = Position::Start;
    let mut found = Vec::new();
    while position != Position::End {
        let mut left = 7;
        let mut add = |name: Name<'_>, node, kind| {
            left -= 1;
            if left > 0 {
                found.push((String::from_utf8(name.bytes().into()).unwrap(), node, kind));
            }
            left > 0
        };
        position = files.list(directory, position, &mut add).unwrap();
    }
    assert_eq!(found, many);
    for index in 0..NAMES {
        let path = format!("Molti nomi/nome NUMERO {index:03}.txt");
        assert_eq!(find(&mut files, &path).unwrap().node, many[0].1);
    }
    for path in [
        "Molti nomi/Nome numero 1505.txt",
        "Molti nomi/A",
        "Molti nomi/z",
    ] {
        assert_eq!(find(&mut files, path), Err(Error::NotFound));
    }
}

#[test]
fn names_ignore_case_unless_they_are_ambiguous() {
    let mut image = image();
    let mut files = NtfsFileSystem::mount(&mut image).unwrap();
    for path in [
        "RELAZIONE finale.TXT",
        "perch~1.txt",
        "PERCHÉ è così 日本 🎵.TXT",
    ] {
        assert_eq!(
            find(&mut files, path).map(|info| info.kind),
            Ok(Kind::File),
            "{path}"
        );
    }
    assert_eq!(read(&mut files, "Maiuscole").unwrap(), b"Maiuscole");
    assert_eq!(read(&mut files, "MAIUSCOLE").unwrap(), b"MAIUSCOLE");
    assert!(read(&mut files, "maiuscole").is_ok());
    // Un nome di 300 byte si vede accorciato, e si apre così.
    assert_eq!(read(&mut files, &"日".repeat(85)).unwrap(), b"lungo");
    assert_eq!(find(&mut files, &"日".repeat(84)), Err(Error::NotFound));
}

#[test]
fn internal_elements_are_hidden() {
    let mut image = image();
    let mut files = NtfsFileSystem::mount(&mut image).unwrap();
    for name in ["$MFT", "$Bitmap", "$Extend"] {
        assert_eq!(find(&mut files, name), Err(Error::NotFound));
    }
    for node in [0, 1, 5, 6, 1 << 48, 1000, u64::MAX] {
        assert_eq!(files.info(Node(node)), Err(Error::NotFound));
    }
}

#[test]
fn information_and_refusals() {
    let mut image = image();
    let mut files = NtfsFileSystem::mount(&mut image).unwrap();
    let space = files.space();
    assert_eq!(space.total, 30_719 / 8 * 4096);
    assert!((5 << 20..12 << 20).contains(&space.free), "{space:?}");
    let info = find(&mut files, "Vacanze al mare/foto.raw").unwrap();
    assert_eq!(info.length, 1_000_003);
    // Dopo il 2026.
    assert!((1_767_000_000..4_000_000_000).contains(&info.modified));

    let root = files.root();
    assert_eq!(files.read(root, 0, &mut [0]), Err(Error::IsDirectory));
    assert_eq!(
        files.find(info.node, Name::new(b"a").unwrap()),
        Err(Error::NotDirectory)
    );
    assert_eq!(files.write(info.node, 0, &[1]), Err(Error::ReadOnly));
    assert_eq!(files.set_length(info.node, 0), Err(Error::ReadOnly));
    assert_eq!(
        files.create(root, Name::new(b"a").unwrap(), Kind::File),
        Err(Error::ReadOnly)
    );
}

/// Descrizione di un elemento nel disco.
fn position(image: &mut Image, path: &str) -> usize {
    let mut files = NtfsFileSystem::mount(image).unwrap();
    let node = find(&mut files, path).unwrap().node;
    // La tabella del volume di prova è in un solo pezzo.
    let table = files.volume.layout.table * files.volume.layout.cluster;
    table as usize + number(node) as usize * files.volume.layout.record
}

/// Posizione di un attributo nella descrizione.
fn attribute(data: &[u8], kind: u32) -> usize {
    let mut position = usize::from(short(data, 20).unwrap());
    while word(data, position).unwrap() != kind {
        position += word(data, position + 4).unwrap() as usize;
    }
    position
}

#[test]
fn encrypted_files_and_special_links_are_not_opened() {
    let mut image = image();
    let start = position(&mut image, "Vacanze al mare/foto.raw");
    let data = start + attribute(&image.data[start..], DATA);
    image.data[data + 13] |= 0x40;
    let mut files = NtfsFileSystem::mount(&mut image).unwrap();
    let info = find(&mut files, "Vacanze al mare/foto.raw").unwrap();
    assert_eq!((info.kind, info.length), (Kind::File, 1_000_003));
    assert_eq!(
        files.read(info.node, 0, &mut [0; 8]),
        Err(Error::Unsupported)
    );

    // Un tipo sconosciuto diventa quello dei collegamenti.
    let start = position(&mut image, "Relazione finale.txt");
    let security = start + attribute(&image.data[start..], 0x50);
    image.data[security] = REPARSE as u8;
    let mut files = NtfsFileSystem::mount(&mut image).unwrap();
    let info = find(&mut files, "Relazione finale.txt").unwrap();
    assert_eq!(info.kind, Kind::Other);
    assert_eq!(
        files.read(info.node, 0, &mut [0; 8]),
        Err(Error::Unsupported)
    );
}

/// Usa tutto ciò che un volume contiene.
fn visit(image: &mut Image) -> Result<(), Error> {
    let mut files = NtfsFileSystem::mount(image)?;
    let mut pending = vec![(files.root(), 0)];
    let mut data = vec![0; 10_000];
    while let Some((node, depth)) = pending.pop() {
        let Ok(info) = files.info(node) else {
            continue;
        };
        for position in [0, info.length / 2, info.length.saturating_sub(5000)] {
            let _ = files.read(node, position, &mut data);
        }
        let mut names = Vec::new();
        let _ = files.list(node, Position::Start, &mut |name, node, _| {
            names.push((name.bytes().to_vec(), node));
            names.len() < 20
        });
        for (name, child) in names {
            let _ = files.find(node, Name::new(&name)?);
            if depth < 3 {
                pending.push((child, depth + 1));
            }
        }
    }
    Ok(())
}

/// Cambia un byte alla volta nelle strutture principali. Il volume può non aprirsi, ma la lettura deve finire.
#[test]
fn altered_volumes_never_block_the_reader() {
    let mut image = image();
    let table = NtfsFileSystem::mount(&mut image)
        .unwrap()
        .volume
        .layout
        .table as usize
        * 4096;
    let places = [
        0..84,
        table..table + 0x200,
        table + 5 * 1024..table + 5 * 1024 + 0x260,
        table + 6 * 1024..table + 6 * 1024 + 0x180,
        position(&mut image, "diviso.raw")..position(&mut image, "diviso.raw") + 0x200,
        position(&mut image, "Compressi/testo.txt")
            ..position(&mut image, "Compressi/testo.txt") + 0x200,
        position(&mut image, "Molti nomi")..position(&mut image, "Molti nomi") + 0x200,
    ];
    for place in places.into_iter().flatten() {
        let original = image.data[place];
        for value in [0, 0xff, original ^ 1, original ^ 0x80] {
            image.data[place] = value;
            image.reads = 0;
            let _ = visit(&mut image);
            assert!(
                image.reads < 400_000,
                "{place:#x} {value:#x}: {} settori",
                image.reads
            );
        }
        image.data[place] = original;
    }
    assert_eq!(visit(&mut image), Ok(()));
}

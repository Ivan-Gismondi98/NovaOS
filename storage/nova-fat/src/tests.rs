//! Le immagini FAT sono create dagli strumenti `mtools`, gli stessi che preparano i volumi di avvio.

extern crate std;

mod changes;
mod exfat;

use std::format;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::string::{String, ToString};
use std::vec;
use std::vec::Vec;

use nova_vfs::{DiskError, SECTOR};

use super::*;
use blocks::Width;
use entry::ENTRY;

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
        self.reads += 1;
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

/// Cartella temporanea, rimossa alla fine.
struct Directory(PathBuf);

impl Directory {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nova-fat-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn run(&self, program: &str, arguments: &[&str]) {
        let mut command = Command::new(program);
        command.args(["-i", "disco"]).args(arguments);
        command
            .env("MTOOLSRC", "/dev/null")
            .env("LC_ALL", "C.UTF-8");
        let output = command.current_dir(&self.0).output();
        let output = output.expect("mtools non è installato");
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{program} {arguments:?}: {text}");
    }

    fn write(&self, name: &str, data: &[u8]) {
        std::fs::write(self.0.join(name), data).unwrap();
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn content(length: usize) -> Vec<u8> {
    (0..length)
        .map(|index| (index * 7 + index / 251) as u8)
        .collect()
}

const LONG: &str = "Relazione finale, perché no.txt";
const LARGE: usize = 200_001;

/// Disco con file, cartelle e un file i cui blocchi non sono vicini.
fn image(name: &str, sectors: usize, options: &[&str]) -> Image {
    let directory = Directory::new(name);
    directory.write("disco", &vec![0; sectors * SECTOR]);
    // Il numero di settori riguarda quelli del filesystem, che possono essere più grandi.
    let scale = if options.contains(&"-M") { 4 } else { 1 };
    let sectors = (sectors / scale).to_string();
    let mut format = vec!["-T", &sectors, "-h", "64", "-s", "32", "-v", "PROVA"];
    format.extend(options);
    directory.run(
        "mformat",
        &(format.into_iter().chain(["::"])).collect::<Vec<_>>(),
    );
    directory.write("breve", b"ciao\n");
    directory.write("vuoto", b"");
    directory.write("grande", &content(LARGE));
    directory.run("mmd", &["::/Foto", "::/Foto/Estate 2026"]);
    directory.run("mcopy", &["breve", &format!("::/{LONG}")]);
    directory.run("mcopy", &["breve", "::/LEGGIMI.TXT"]);
    // Il posto lasciato da un file rimosso divide quello successivo.
    directory.run("mcopy", &["breve", "::/tolto"]);
    directory.run("mcopy", &["vuoto", "::/vuoto"]);
    directory.run("mcopy", &["breve", "::/dopo"]);
    directory.run("mdel", &["::/tolto"]);
    directory.run("mcopy", &["grande", "::/Foto/Estate 2026/mare.raw"]);
    let data = std::fs::read(directory.path().join("disco")).unwrap();
    Image { data, reads: 0 }
}

/// FAT12, FAT16 e FAT32, anche con settori più grandi.
fn images(name: &str) -> [(Image, Width); 4] {
    [
        (
            image(&format!("{name}-12"), 4096, &["-c", "4"]),
            Width::Bits12,
        ),
        (
            image(&format!("{name}-16"), 32768, &["-c", "4"]),
            Width::Bits16,
        ),
        (
            image(&format!("{name}-32"), 81920, &["-F", "-c", "1"]),
            Width::Bits28,
        ),
        (
            image(&format!("{name}-large"), 32768, &["-M", "2048", "-c", "1"]),
            Width::Bits16,
        ),
    ]
}

fn names(files: &mut impl FileSystem, directory: Node, count: usize) -> Vec<(String, Kind)> {
    let mut names = Vec::new();
    let mut position = Position::Start;
    while position != Position::End {
        let mut left = count;
        let mut visit = |name: Name<'_>, _, kind| {
            if left == 0 {
                return false;
            }
            left -= 1;
            names.push((String::from_utf8(name.bytes().to_vec()).unwrap(), kind));
            true
        };
        position = files.list(directory, position, &mut visit).unwrap();
    }
    names
}

fn find(files: &mut impl FileSystem, path: &str) -> Result<Info, Error> {
    let mut info = files.info(files.root())?;
    for name in path.split('/') {
        info = files.find(info.node, Name::new(name.as_bytes())?)?;
    }
    Ok(info)
}

fn read_all(files: &mut impl FileSystem, node: Node, length: usize) -> Vec<u8> {
    let mut data = Vec::new();
    loop {
        let mut part = vec![0; length];
        let count = files.read(node, data.len() as u64, &mut part).unwrap();
        data.extend(&part[..count]);
        if count < length {
            return data;
        }
    }
}

#[test]
fn files_written_by_others_are_read() {
    for (mut image, width) in images("read") {
        let mut files = FatFileSystem::mount(&mut image).unwrap();
        assert_eq!(files.blocks.area.width, width);
        let expected = [
            ("Foto", Kind::Directory),
            (LONG, Kind::File),
            ("LEGGIMI.TXT", Kind::File),
            ("vuoto", Kind::File),
            ("dopo", Kind::File),
        ];
        let expected = expected.map(|(name, kind)| (name.to_string(), kind));
        for count in [1, 2, 100] {
            let mut found = names(&mut files, ROOT, count);
            // Un elemento nuovo può prendere il posto di uno rimosso.
            found.sort_by(|a, b| a.0.cmp(&b.0));
            let mut expected = expected.to_vec();
            expected.sort_by(|a, b| a.0.cmp(&b.0));
            assert_eq!(found, expected);
        }

        for name in [
            LONG,
            "relazione FINALE, PERCHÉ no.txt",
            "leggimi.txt",
            "RELAZI~1.TXT",
        ] {
            let info = find(&mut files, name).unwrap();
            let mut data = [0; 10];
            assert_eq!(files.read(info.node, 0, &mut data), Ok(5), "{name}");
            assert_eq!(&data[..5], b"ciao\n");
            assert_eq!(files.info(info.node), Ok(info));
            assert!(info.modified > 1_700_000_000);
        }
        let empty = find(&mut files, "vuoto").unwrap();
        assert_eq!(
            (empty.length, files.read(empty.node, 0, &mut [0; 9])),
            (0, Ok(0))
        );

        let large = find(&mut files, "foto/estate 2026/MARE.RAW").unwrap();
        assert_eq!(large.length, LARGE as u64);
        let known = content(LARGE);
        for length in [1000, 512, 4096, 65536, LARGE + 1] {
            let data = read_all(&mut files, large.node, length);
            assert!(data == known, "letture da {length} byte");
        }
        // Anche all'indietro e oltre la fine.
        for position in [150_000, 70_001, 511, 0] {
            let mut data = [0; 1025];
            assert_eq!(files.read(large.node, position as u64, &mut data), Ok(1025));
            assert_eq!(data, known[position..][..1025]);
        }
        assert_eq!(files.read(large.node, LARGE as u64 + 1, &mut [0; 9]), Ok(0));

        let space = files.space();
        assert!(space.free > space.total / 2 && space.free < space.total);
    }
}

#[test]
fn wrong_requests_are_refused() {
    let mut image = image("wrong", 4096, &["-c", "4"]);
    let mut files = FatFileSystem::mount(&mut image).unwrap();
    let file = find(&mut files, "dopo").unwrap().node;
    let directory = find(&mut files, "Foto").unwrap().node;
    let name = Name::new(b"nuovo").unwrap();
    assert_eq!(files.find(ROOT, name), Err(Error::NotFound));
    assert_eq!(files.find(file, name), Err(Error::NotDirectory));
    for directory in [directory, ROOT] {
        assert_eq!(files.read(directory, 0, &mut [0]), Err(Error::IsDirectory));
    }
    assert_eq!(files.info(Node(1)), Err(Error::Invalid));
    assert_eq!(files.info(Node(u64::MAX)), Err(Error::Invalid));
    assert_eq!(files.create(ROOT, name, Kind::File), Err(Error::ReadOnly));
    assert_eq!(files.write(file, 0, b"a"), Err(Error::ReadOnly));
}

#[test]
fn other_formats_are_not_confused_with_fat() {
    let result = |data: Vec<u8>| {
        let mut image = Image { data, reads: 0 };
        FatFileSystem::mount(&mut image).err()
    };
    assert_eq!(result(Vec::new()), Some(Error::Device));
    assert_eq!(result(vec![0; 1 << 20]), Some(Error::Damaged));
    for (name, error) in [
        (b"EXFAT   ", Error::Damaged),
        (b"NTFS    ", Error::Unsupported),
    ] {
        let mut data = vec![0; 1 << 20];
        data[3..11].copy_from_slice(name);
        data[510..512].copy_from_slice(&[0x55, 0xaa]);
        assert_eq!(result(data), Some(error));
    }
    let mut short = image("short", 4096, &["-c", "4"]).data;
    short.truncate(2048 * SECTOR);
    assert_eq!(result(short), Some(Error::Damaged));
}

/// Usa tutto ciò che trova. Gli errori sono ammessi.
fn explore(image: &mut Image) {
    image.reads = 0;
    if let Ok(mut files) = FatFileSystem::mount(&mut *image) {
        let mut waiting = vec![(ROOT, 0)];
        let mut count = 0;
        while let Some((directory, depth)) = waiting.pop() {
            let mut position = Position::Start;
            while position != Position::End && count < 100 {
                count += 1;
                let mut found = None;
                let mut visit = |_: Name<'_>, node, kind| {
                    found.is_none() && {
                        found = Some((node, kind));
                        true
                    }
                };
                match files.list(directory, position, &mut visit) {
                    Ok(next) => position = next,
                    Err(_) => break,
                }
                match found {
                    Some((node, Kind::Directory)) if depth < 4 => waiting.push((node, depth + 1)),
                    Some((node, _)) => {
                        let _ = files.info(node);
                        for position in [0, 100_000, u64::from(u32::MAX) - 1] {
                            let _ = files.read(node, position, &mut [0; 3000]);
                        }
                    }
                    None => {}
                }
            }
        }
    }
    assert!(image.reads < 200_000, "{} letture", image.reads);
}

/// Primi byte della descrizione del disco, della tabella dei blocchi e della cartella principale.
fn parts(image: &mut Image, root_length: usize) -> [(u64, usize); 3] {
    let mut files = FatFileSystem::mount(image).unwrap();
    let place = files.place(ROOT).unwrap();
    let root = files.blocks.directory_sector(place, 0).unwrap().unwrap();
    [(0, 128), (files.blocks.area.table, 64), (root, root_length)]
}

/// Cambia un byte alla volta.
fn damage(image: &mut Image, parts: [(u64, usize); 3]) {
    for (sector, length) in parts {
        let start = sector as usize * SECTOR;
        for position in start..start + length {
            let known = image.data[position];
            for value in [
                0,
                1,
                0x0f,
                0x10,
                0x7f,
                0x80,
                0xe5,
                0xff,
                known ^ 1,
                known ^ 2,
            ] {
                image.data[position] = value;
                explore(image);
            }
            image.data[position] = known;
        }
    }
}

#[test]
fn damaged_disks_are_harmless() {
    for (options, sectors) in [(&["-c", "4"][..], 4096), (&["-F", "-c", "1"], 81920)] {
        let mut image = image(&format!("damaged-{sectors}"), sectors, options);
        let parts = parts(&mut image, 480);
        damage(&mut image, parts);
    }
}

#[test]
fn a_chain_that_never_ends_is_an_error() {
    let mut image = image("loop", 32768, &["-c", "4"]);
    let mut files = FatFileSystem::mount(&mut image).unwrap();
    let large = find(&mut files, "Foto/Estate 2026/mare.raw").unwrap().node;
    let first = files.element(large).unwrap().chain.first;
    let table = files.blocks.area.table as usize * SECTOR;
    let place = table + 2 * first as usize;
    // Il primo blocco rimanda a sé stesso.
    image.data[place..place + 2].copy_from_slice(&(first as u16).to_le_bytes());
    let mut files = FatFileSystem::mount(&mut image).unwrap();
    let mut data = vec![0; LARGE];
    assert_eq!(files.read(large, 0, &mut data), Ok(LARGE));
    assert!(data[..2048] == data[2048..4096]);

    let directory = find(&mut files, "Foto").unwrap().node;
    let first = files.element(directory).unwrap().chain.first;
    let start = files.blocks.area.sector(first) as usize * SECTOR;
    let place = table + 2 * first as usize;
    image.data[place..place + 2].copy_from_slice(&(first as u16).to_le_bytes());
    // Una cartella piena di elementi rimossi, senza fine.
    for entry in image.data[start..start + 2048].chunks_mut(ENTRY) {
        entry[0] = 0xe5;
    }
    let mut files = FatFileSystem::mount(&mut image).unwrap();
    assert_eq!(names(&mut files, directory, 100), []);
}

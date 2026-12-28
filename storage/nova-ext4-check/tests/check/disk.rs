//! Dischi in memoria con molti tipi di contenuto, e controllo indipendente con `e2fsck`.

use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::ops::Range;
use std::os::unix::fs::FileExt as _;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::rc::Rc;
use std::{env, fs, process};

use nova_filesystem::Ext4FileSystem;
use nova_vfs::{Disk, DiskError, FileSystem, Kind, Name, Position, SECTOR};

/// Le copie indicano lo stesso disco.
#[derive(Clone)]
pub(crate) struct Memory {
    pub(crate) data: Rc<RefCell<Vec<u8>>>,
    pub(crate) writes: Rc<Cell<usize>>,
    /// Dopo questo numero di scritture il disco smette di rispondere.
    pub(crate) limit: usize,
    /// Settori che non si leggono.
    pub(crate) faulty: Range<u64>,
}

impl Memory {
    pub(crate) fn new(data: Vec<u8>) -> Self {
        Self {
            data: Rc::new(RefCell::new(data)),
            writes: Rc::default(),
            limit: usize::MAX,
            faulty: 0..0,
        }
    }

    pub(crate) fn copy(&self) -> Vec<u8> {
        self.data.borrow().clone()
    }
}

impl Disk for Memory {
    fn sectors(&self) -> u64 {
        (self.data.borrow().len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let end = sector + (target.len() / SECTOR) as u64;
        if sector < self.faulty.end && self.faulty.start < end {
            return Err(DiskError);
        }
        let start = sector as usize * SECTOR;
        let data = self.data.borrow();
        let source = data.get(start..start + target.len());
        target.copy_from_slice(source.ok_or(DiskError)?);
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        if self.writes.get() == self.limit {
            return Err(DiskError);
        }
        self.writes.set(self.writes.get() + 1);
        let start = sector as usize * SECTOR;
        self.data.borrow_mut()[start..start + source.len()].copy_from_slice(source);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

pub(crate) fn now() -> u64 {
    1_790_000_000
}

/// File o cartella temporanei, eliminati alla fine.
struct Temporary(PathBuf);

impl Temporary {
    fn new(kind: &str) -> Self {
        thread_local!(static NEXT: Cell<u32> = const { Cell::new(0) });
        let number = NEXT.replace(NEXT.get() + 1);
        let thread = std::thread::current().id();
        let name = format!("nova-check-{kind}-{}-{thread:?}-{number}", process::id());
        Self(env::temp_dir().join(name))
    }

    fn run(&self, program: &str, arguments: &[&str]) -> Output {
        Command::new(program)
            .args(arguments)
            .arg(&self.0)
            .output()
            .unwrap_or_else(|error| panic!("{program}, dal pacchetto e2fsprogs: {error}"))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Filesystem creato e riempito dagli strumenti di Linux: file di ogni dimensione, cartelle una dentro l'altra e una
/// con un indice, collegamenti e attributi.
pub(crate) fn linux(length: usize, options: &[&str]) -> Vec<u8> {
    let source = Temporary::new("cartella");
    let root = &source.0;
    fs::create_dir_all(root.join("uno/due/tre")).unwrap();
    fs::create_dir(root.join("molti")).unwrap();
    for index in 0..500 {
        let name = format!("molti/un file con un nome piuttosto lungo {index}");
        fs::write(root.join(name), index.to_string()).unwrap();
    }
    for (index, length) in [0, 1, 4096, 70_000, 900_000].into_iter().enumerate() {
        let data: Vec<_> = (0..length).map(|at| (at / 7 + index) as u8).collect();
        fs::write(root.join(format!("uno/due/file{index}")), data).unwrap();
    }
    fs::hard_link(root.join("uno/due/file3"), root.join("uno/altro nome")).unwrap();
    #[cfg(unix)]
    for (target, name) in [("due/file1", "breve"), (&"lungo/".repeat(30), "lungo")] {
        std::os::unix::fs::symlink(target, root.join("uno").join(name)).unwrap();
    }

    let image = Temporary::new("disco");
    fs::write(&image.0, vec![0; length]).unwrap();
    let mut arguments = vec!["-q", "-F", "-t", "ext4", "-d", root.to_str().unwrap()];
    arguments.extend(options);
    let output = image.run("mke2fs", &arguments);
    assert!(output.status.success(), "{output:?}");
    // Un attributo breve sta accanto al file, uno lungo in un blocco a parte.
    let mut commands = String::from("ea_set /uno/due/file1 user.nota breve\n");
    let long = "x".repeat(900);
    writeln!(commands, "ea_set /uno/due/file2 user.nota {long}").unwrap();
    let script = Temporary::new("comandi");
    fs::write(&script.0, commands).unwrap();
    let script = script.0.to_str().unwrap();
    let output = image.run("debugfs", &["-w", "-f", script]);
    assert!(output.status.success(), "{output:?}");
    // Crea l'indice delle cartelle grandi.
    let output = image.run("e2fsck", &["-f", "-y", "-D"]);
    assert!(matches!(output.status.code(), Some(0 | 1)), "{output:?}");
    fs::read(&image.0).unwrap()
}

/// Filesystem creato e riempito da NOVA OS.
pub(crate) fn nova(length: usize) -> Vec<u8> {
    let disk = Memory::new(vec![0; length]);
    nova_filesystem::format(disk.clone(), now).unwrap();
    let mut volume = Ext4FileSystem::mount(disk.clone(), now).unwrap();
    let mut folder = volume.root();
    for level in 0..4 {
        for index in 0..if level == 1 { 300 } else { 5 } {
            let name = format!("un file con un nome piuttosto lungo {index}");
            let name = Name::new(name.as_bytes()).unwrap();
            let file = volume.create(folder, name, Kind::File).unwrap().node;
            let data = vec![(index % 250) as u8 + 1; index * 900 * level];
            volume
                .write(file, 0, &data[..data.len().min(200_000)])
                .unwrap();
        }
        let name = Name::new(b"cartella").unwrap();
        folder = volume.create(folder, name, Kind::Directory).unwrap().node;
    }
    volume.unmount().unwrap();
    disk.copy()
}

/// Contenuto di ogni file, con il suo percorso.
pub(crate) fn contents(data: &[u8]) -> Vec<(String, Vec<u8>)> {
    contents_of(&mut Ext4FileSystem::mount(Memory::new(data.to_vec()), now).unwrap())
}

pub(crate) fn contents_of(volume: &mut dyn FileSystem) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut folders = vec![(String::new(), volume.root())];
    while let Some((path, folder)) = folders.pop() {
        let mut names = Vec::new();
        volume
            .list(folder, Position::Start, &mut |name, _, _| {
                names.push(name.bytes().to_vec());
                true
            })
            .unwrap();
        for name in names {
            let info = volume.find(folder, Name::new(&name).unwrap()).unwrap();
            let path = format!("{path}/{}", String::from_utf8_lossy(&name));
            match info.kind {
                Kind::Directory => folders.push((path, info.node)),
                Kind::File => {
                    let mut data = vec![0; info.length as usize];
                    let read = volume.read(info.node, 0, &mut data).unwrap();
                    assert_eq!(read, data.len());
                    found.push((path, data));
                }
                _ => found.push((path, Vec::new())),
            }
        }
    }
    found.sort();
    found
}

/// Esito e messaggi di `e2fsck`, che non modifica nulla.
pub(crate) fn e2fsck(data: &[u8]) -> (bool, String) {
    let image = Temporary::new("controllo");
    fs::write(&image.0, data).unwrap();
    let output = image.run("e2fsck", &["-f", "-n"]);
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    (output.status.code() == Some(0), text)
}

/// Modifica il disco con `debugfs`.
pub(crate) fn debugfs(data: &[u8], command: &str) -> Vec<u8> {
    let image = Temporary::new("modifica");
    fs::write(&image.0, data).unwrap();
    let output = image.run("debugfs", &["-w", "-R", command]);
    assert!(output.status.success(), "{output:?}");
    fs::read(&image.0).unwrap()
}

/// Blocco del disco in cui si trova una parte del file.
pub(crate) fn block_of(data: &[u8], path: &str, index: usize) -> usize {
    let image = Temporary::new("blocco");
    fs::write(&image.0, data).unwrap();
    let output = image.run("debugfs", &["-R", &format!("bmap {path} {index}")]);
    let text = String::from_utf8(output.stdout).unwrap();
    text.trim().parse().unwrap()
}

/// Disco grande in un file, che occupa solo ciò che contiene.
pub(crate) struct Image(Temporary);

pub(crate) struct Open {
    file: fs::File,
    pub(crate) writes: Rc<Cell<usize>>,
    pub(crate) limit: usize,
}

impl Image {
    pub(crate) fn new(length: u64) -> Self {
        let image = Temporary::new("grande");
        fs::File::create(&image.0).unwrap().set_len(length).unwrap();
        Self(image)
    }

    pub(crate) fn resize(&self, length: u64) {
        let file = fs::OpenOptions::new().write(true).open(&self.0.0).unwrap();
        file.set_len(length).unwrap();
    }

    pub(crate) fn copy(&self) -> Self {
        let copy = Temporary::new("copia");
        let output = copy.run("cp", &["--sparse=always", self.0.0.to_str().unwrap()]);
        assert!(output.status.success(), "{output:?}");
        Self(copy)
    }

    /// Crea un filesystem vuoto con gli strumenti di Linux.
    pub(crate) fn make(&self, options: &str) {
        let output = self.0.run(
            "mke2fs",
            &["-q", "-F", "-t", "ext4", "-b", "4096", "-O", options],
        );
        assert!(output.status.success(), "{output:?}");
    }

    pub(crate) fn disk(&self) -> Open {
        let mut options = fs::OpenOptions::new();
        Open {
            file: options.read(true).write(true).open(&self.0.0).unwrap(),
            writes: Rc::default(),
            limit: usize::MAX,
        }
    }

    pub(crate) fn contents(&self) -> Vec<(String, Vec<u8>)> {
        let mut volume = Ext4FileSystem::mount(self.disk(), now).unwrap();
        let found = contents_of(&mut volume);
        volume.unmount().unwrap();
        found
    }

    pub(crate) fn check(&self, name: &str) {
        let output = self.0.run("e2fsck", &["-f", "-n"]);
        assert!(output.status.success(), "{name}: {output:?}");
    }
}

impl Disk for Open {
    fn sectors(&self) -> u64 {
        self.file.metadata().unwrap().len() / SECTOR as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let read = self.file.read_exact_at(target, sector * SECTOR as u64);
        read.map_err(|_| DiskError)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        if self.writes.get() == self.limit {
            return Err(DiskError);
        }
        self.writes.set(self.writes.get() + 1);
        let written = self.file.write_all_at(source, sector * SECTOR as u64);
        written.map_err(|_| DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

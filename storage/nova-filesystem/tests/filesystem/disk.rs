//! Disco in memoria che ricorda l'ordine delle scritture, e controllo indipendente con `e2fsck`.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::rc::Rc;
use std::{env, fs, process};

use nova_filesystem::{Disk, DiskError, Ext4FileSystem, SECTOR};
use nova_vfs::Name;

pub(crate) type Volume = Ext4FileSystem<Memory>;

pub(crate) enum Event {
    Write(usize, Vec<u8>),
    Flush,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) data: RefCell<Vec<u8>>,
    pub(crate) events: RefCell<Vec<Event>>,
    pub(crate) read_only: Cell<bool>,
    /// Ogni scrittura fallisce.
    pub(crate) broken: Cell<bool>,
}

/// Le copie indicano lo stesso disco.
#[derive(Clone, Default)]
pub(crate) struct Memory(pub(crate) Rc<State>);

impl Memory {
    pub(crate) fn new(data: Vec<u8>) -> Self {
        let disk = Self::default();
        disk.0.data.replace(data);
        disk
    }

    pub(crate) fn mount(&self) -> Volume {
        Volume::mount(self.clone(), now).unwrap()
    }
}

impl Disk for Memory {
    fn sectors(&self) -> u64 {
        (self.0.data.borrow().len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        self.0.read_only.get()
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let start = sector as usize * SECTOR;
        target.copy_from_slice(&self.0.data.borrow()[start..start + target.len()]);
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        assert!(!self.0.read_only.get(), "scrittura su un disco protetto");
        if self.0.broken.get() {
            return Err(DiskError);
        }
        let start = sector as usize * SECTOR;
        self.0.data.borrow_mut()[start..start + source.len()].copy_from_slice(source);
        let event = Event::Write(start, source.to_vec());
        self.0.events.borrow_mut().push(event);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.0.events.borrow_mut().push(Event::Flush);
        Ok(())
    }
}

pub(crate) fn now() -> u64 {
    1_790_000_000
}

pub(crate) fn name(name: &str) -> Name<'_> {
    Name::new(name.as_bytes()).unwrap()
}

/// File temporaneo, eliminato alla fine.
struct Image(PathBuf);

impl Image {
    fn new(data: &[u8]) -> Self {
        thread_local!(static NEXT: Cell<u32> = const { Cell::new(0) });
        let number = NEXT.replace(NEXT.get() + 1);
        let thread = std::thread::current().id();
        let name = format!("nova-ext4-{}-{thread:?}-{number}.img", process::id());
        let image = Self(env::temp_dir().join(name));
        fs::write(&image.0, data).unwrap();
        image
    }

    fn run(&self, program: &str, arguments: &[&str]) -> Output {
        Command::new(program)
            .args(arguments)
            .arg(&self.0)
            .output()
            .unwrap_or_else(|error| panic!("{program}, dal pacchetto e2fsprogs: {error}"))
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Filesystem creato dagli strumenti di Linux.
pub(crate) fn linux_format(length: usize) -> Vec<u8> {
    let image = Image::new(&vec![0; length]);
    let output = image.run("mkfs.ext4", &["-q", "-F", "-b", "4096"]);
    assert!(output.status.success(), "{output:?}");
    fs::read(&image.0).unwrap()
}

/// Controlla con `e2fsck` un filesystem chiuso: nessuna differenza è ammessa.
pub(crate) fn check(data: &[u8]) {
    let output = Image::new(data).run("e2fsck", &["-f", "-n"]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{text}");
}

/// Controlla che `e2fsck` completi da solo le modifiche interrotte, senza trovare altri errori.
pub(crate) fn check_recovery(data: &[u8]) {
    let output = Image::new(data).run("e2fsck", &["-f", "-p"]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(matches!(output.status.code(), Some(0 | 1)), "{text}");
}

pub(crate) struct Random(pub(crate) u64);

impl Random {
    pub(crate) fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit
    }
}

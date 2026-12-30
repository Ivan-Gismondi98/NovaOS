//! Memoria usata dal filesystem mentre si installano applicazioni con migliaia di file, su un disco grande. È una prova
//! separata perché conta ogni byte del programma.

#![allow(clippy::unwrap_used)]
#![allow(unsafe_code, reason = "un allocatore che conta la memoria")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::FileExt;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, process};

use nova_filesystem::{Disk, DiskError, Ext4FileSystem};
use nova_vfs::{FileSystem, Kind, Name, Node};

struct Counter;

static USED: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: ogni richiesta passa invariata all'allocatore del sistema.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let used = USED.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        MOST.fetch_max(used, Ordering::Relaxed);
        // SAFETY: garantito da chi chiama.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, start: *mut u8, layout: Layout) {
        USED.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: garantito da chi chiama.
        unsafe { System.dealloc(start, layout) }
    }
}

#[global_allocator]
static COUNTER: Counter = Counter;

/// Disco in un file, che occupa solo ciò che contiene.
struct Sparse(File);

const SECTOR: u64 = 512;
/// Come il disco di `cargo nova desktop`: il registro di ext4 è tanto più grande quanto più lo è il disco.
const LENGTH: u64 = 9 << 30;

impl Disk for Sparse {
    fn sectors(&self) -> u64 {
        LENGTH / SECTOR
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.0.read_exact_at(target, sector * SECTOR).unwrap();
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.0.write_all_at(source, sector * SECTOR).unwrap();
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

fn create(files: &mut impl FileSystem, folder: Node, name: &str, kind: Kind) -> Node {
    let name = Name::new(name.as_bytes()).unwrap();
    files.create(folder, name, kind).unwrap().node
}

/// `sync_every` file tra un salvataggio e l'altro.
fn install(files: &mut impl FileSystem, name: &str, sync_every: usize) {
    let root = files.root();
    let application = create(files, root, name, Kind::Directory);
    let content = [7; 6000];
    let mut folder = application;
    for index in 0..4000 {
        if index % 20 == 0 {
            folder = create(files, application, &format!("{index}"), Kind::Directory);
        }
        let file = create(files, folder, &format!("{index}.txt"), Kind::File);
        files.write(file, 0, &content).unwrap();
        if index % sync_every == 0 {
            files.sync().unwrap();
        }
    }
    files.sync().unwrap();
}

#[test]
fn installing_many_files_needs_little_memory() {
    let path = env::temp_dir().join(format!("nova-installazione-{}", process::id()));
    File::create(&path).unwrap().set_len(LENGTH).unwrap();
    let made = Command::new("mkfs.ext4")
        .args(["-q", "-F", "-b", "4096"])
        .arg(&path)
        .status();
    assert!(made.unwrap().success());
    let disk = OpenOptions::new().read(true).write(true).open(&path);
    let mut files = Ext4FileSystem::mount(Sparse(disk.unwrap()), || 1_800_000_000).unwrap();
    let before = USED.load(Ordering::Relaxed);
    let mut peaks = Vec::new();
    // Con pochi salvataggi le modifiche attendono tutte insieme, con molti restano da riportare al loro posto.
    for (index, sync_every) in [100, 100, 100, 100, 100, 100, 4000, 10]
        .into_iter()
        .enumerate()
    {
        MOST.store(USED.load(Ordering::Relaxed), Ordering::Relaxed);
        install(&mut files, &format!("applicazione-{index}"), sync_every);
        peaks.push(MOST.load(Ordering::Relaxed) - before);
    }
    files.unmount().unwrap();
    let checked = Command::new("e2fsck").arg("-fn").arg(&path).output();
    fs::remove_file(&path).unwrap();
    println!("Memoria in più: {peaks:?} byte");
    assert!(peaks.iter().all(|peak| *peak < 3 << 20), "{peaks:?} byte");
    let checked = checked.unwrap();
    assert!(checked.status.success(), "{checked:?}");
}

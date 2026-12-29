//! Memoria usata dal filesystem per eliminare un file grande. È una prova separata perché conta ogni byte del
//! programma.

#![allow(clippy::unwrap_used)]
#![allow(unsafe_code, reason = "un allocatore che conta la memoria")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use nova_filesystem::{Disk, DiskError, Ext4FileSystem};
use nova_vfs::{FileSystem, Kind, Name};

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

const SECTOR: usize = 512;
type Sector = [u8; SECTOR];

/// Disco che conserva solo i settori con un contenuto, così un file di zeri non pesa.
struct Sparse(HashMap<u64, Sector>);

impl Disk for Sparse {
    fn sectors(&self) -> u64 {
        (1 << 30) / SECTOR as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        for (number, part) in (sector..).zip(target.as_chunks_mut::<SECTOR>().0) {
            part.copy_from_slice(self.0.get(&number).unwrap_or(&[0; SECTOR]));
        }
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        for (number, part) in (sector..).zip(source.as_chunks().0) {
            if *part == [0; SECTOR] {
                self.0.remove(&number);
            } else {
                self.0.insert(number, *part);
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

#[test]
fn deleting_a_large_file_needs_little_memory() {
    const PART: usize = 256 << 10;
    let now = || 1_800_000_000;
    // Lo spazio per i settori scritti c'è già, così la prova misura solo il filesystem.
    let disk = Sparse(HashMap::with_capacity(1 << 17));
    let disk = nova_filesystem::format(disk, now).unwrap();
    let mut files = Ext4FileSystem::mount(disk, now).unwrap();
    let root = files.root();
    let name = Name::new(b"filmato").unwrap();
    let node = files.create(root, name, Kind::File).unwrap().node;
    let part = vec![0; PART];
    for index in 0..(640 << 20) / PART as u64 {
        files.write(node, index * PART as u64, &part).unwrap();
    }
    files.sync().unwrap();

    let before = USED.load(Ordering::Relaxed);
    MOST.store(before, Ordering::Relaxed);
    let removed = files.remove(root, name).unwrap().unwrap();
    files.release(removed).unwrap();
    let most = MOST.load(Ordering::Relaxed) - before;
    assert!(most < 512 << 10, "{most} byte in più");
}

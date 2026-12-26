//! Memoria usata dal filesystem dopo molte modifiche. È una prova separata perché conta ogni byte del
//! programma.

#![allow(clippy::unwrap_used)]
#![allow(unsafe_code, reason = "un allocatore che conta la memoria")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use nova_filesystem::{Disk, DiskError, Ext4FileSystem};
use nova_vfs::{FileSystem, Kind, Name};

struct Counter;

static USED: AtomicUsize = AtomicUsize::new(0);

// SAFETY: ogni richiesta passa invariata all'allocatore del sistema.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        USED.fetch_add(layout.size(), Ordering::Relaxed);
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

/// Disco di dimensione fissa, che non conserva altro che il proprio contenuto.
#[derive(Clone)]
struct Fixed(Rc<RefCell<Vec<u8>>>);

const SECTOR: usize = 512;

impl Disk for Fixed {
    fn sectors(&self) -> u64 {
        (self.0.borrow().len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let start = sector as usize * SECTOR;
        target.copy_from_slice(&self.0.borrow()[start..start + target.len()]);
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        let start = sector as usize * SECTOR;
        self.0.borrow_mut()[start..start + source.len()].copy_from_slice(source);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

#[test]
fn saved_changes_do_not_accumulate_in_memory() {
    let now = || 1_800_000_000;
    let disk = Fixed(Rc::new(RefCell::new(vec![0; 64 << 20])));
    nova_filesystem::format(disk.clone(), now).unwrap();
    let mut files = Ext4FileSystem::mount(disk, now).unwrap();
    let root = files.root();
    let node = files.create(root, Name::new(b"scelte").unwrap(), Kind::File);
    let node = node.unwrap().node;
    let mut change = |count: u64| {
        for index in 0..count {
            files.write(node, 0, &index.to_le_bytes()).unwrap();
            files.sync().unwrap();
        }
    };
    // Le cache si riempiono.
    change(100);
    let before = USED.load(Ordering::Relaxed);
    let mut most = 0;
    for _ in 0..20 {
        change(20);
        most = most.max(USED.load(Ordering::Relaxed).saturating_sub(before));
    }
    assert!(most < 1 << 20, "{most} byte in più");
}

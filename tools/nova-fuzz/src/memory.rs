//! Limite alla memoria di una prova: un dato breve non deve farne occupare centinaia di MiB.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Oltre questo limite la memoria risulta esaurita, e il programma termina.
const LIMIT: usize = 512 << 20;

struct Limited;

static USED: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static MEMORY: Limited = Limited;

// SAFETY: tutte le richieste passano, invariate, a quello di sistema.
unsafe impl GlobalAlloc for Limited {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if USED.fetch_add(layout.size(), Relaxed) + layout.size() > LIMIT {
            USED.fetch_sub(layout.size(), Relaxed);
            return std::ptr::null_mut();
        }
        // SAFETY: le condizioni sono quelle di chi chiama.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, data: *mut u8, layout: Layout) {
        USED.fetch_sub(layout.size(), Relaxed);
        // SAFETY: le condizioni sono quelle di chi chiama.
        unsafe { System.dealloc(data, layout) }
    }
}

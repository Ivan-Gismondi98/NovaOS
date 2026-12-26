//! Memoria dinamica per i programmi che usano `alloc`.

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::hint;
use core::ptr::{self, NonNull};
use core::sync::atomic::{AtomicBool, Ordering};

use dlmalloc::{Allocator, Dlmalloc};

use crate::{map, unmap};

/// Pagine chieste al kernel.
struct Pages;

// SAFETY: ogni area arriva da `map`, che ne concede sempre di nuove e azzerate.
unsafe impl Allocator for Pages {
    fn alloc(&self, size: usize) -> (*mut u8, usize, u32) {
        match map(size) {
            Ok(start) => (start.as_ptr(), size, 0),
            Err(_) => (ptr::null_mut(), 0, 0),
        }
    }

    fn remap(&self, _: *mut u8, _: usize, _: usize, _: bool) -> *mut u8 {
        ptr::null_mut()
    }

    fn free_part(&self, start: *mut u8, old_size: usize, new_size: usize) -> bool {
        self.free(start.wrapping_add(new_size), old_size - new_size)
    }

    fn free(&self, start: *mut u8, size: usize) -> bool {
        // SAFETY: `Dlmalloc` restituisce solo memoria ottenuta con `alloc` e non più usata.
        NonNull::new(start).is_some_and(|start| unsafe { unmap(start, size) }.is_ok())
    }

    fn can_release_part(&self, _: u32) -> bool {
        true
    }

    fn allocates_zeros(&self) -> bool {
        true
    }

    fn page_size(&self) -> usize {
        4096
    }
}

/// Memoria dinamica del programma, che cresce chiedendo pagine al kernel. Si usa con
/// `#[global_allocator]`.
pub struct Heap {
    busy: AtomicBool,
    state: UnsafeCell<Dlmalloc<Pages>>,
}

// SAFETY: a `state` si accede solo in `with`, uno alla volta.
unsafe impl Sync for Heap {}

impl Heap {
    #[must_use]
    #[expect(clippy::new_without_default, reason = "serve in una costante")]
    pub const fn new() -> Self {
        Self {
            busy: AtomicBool::new(false),
            state: UnsafeCell::new(Dlmalloc::new_with_allocator(Pages)),
        }
    }

    fn with<T>(&self, action: impl FnOnce(&mut Dlmalloc<Pages>) -> T) -> T {
        while self.busy.swap(true, Ordering::Acquire) {
            crate::yield_now();
            hint::spin_loop();
        }
        // SAFETY: `busy` garantisce che nessun altro usi lo stato fino alla fine dell'azione.
        let result = action(unsafe { &mut *self.state.get() });
        self.busy.store(false, Ordering::Release);
        result
    }
}

// SAFETY: `Dlmalloc` rispetta le stesse regole, con gli stessi parametri.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: garantito da chi chiama.
        self.with(|heap| unsafe { heap.malloc(layout.size(), layout.align()) })
    }

    unsafe fn dealloc(&self, start: *mut u8, layout: Layout) {
        // SAFETY: garantito da chi chiama.
        self.with(|heap| unsafe { heap.free(start, layout.size(), layout.align()) });
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: garantito da chi chiama.
        self.with(|heap| unsafe { heap.calloc(layout.size(), layout.align()) })
    }

    unsafe fn realloc(&self, start: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: garantito da chi chiama.
        self.with(|heap| unsafe { heap.realloc(start, layout.size(), layout.align(), new_size) })
    }
}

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

/// Da qui un blocco ha pagine proprie, che si possono restituire anche se intorno c'è altro ancora in uso. Sono le
/// immagini delle finestre, le fotografie, i file interi.
const LARGE: usize = 1 << 20;
const PAGE: usize = 4096;
/// Byte del blocco, se è grande. Dipende solo da ciò che chi libera la memoria indica di nuovo.
fn large(size: usize, align: usize) -> Option<usize> {
    (size >= LARGE && align <= PAGE).then(|| size.next_multiple_of(PAGE))
}

/// Restituisce le ultime pagine di un blocco grande.
///
/// # Safety
///
/// Il blocco è lungo `length` byte, e nessuno usa quelli dopo `rest`.
unsafe fn shorten(start: *mut u8, length: usize, rest: usize) {
    if let Some(end) = NonNull::new(start.wrapping_add(rest))
        && rest < length
    {
        // SAFETY: garantito da chi chiama.
        let result = unsafe { unmap(end, length - rest) };
        debug_assert!(result.is_ok(), "blocco sconosciuto");
    }
}

/// Memoria dinamica del programma, che cresce chiedendo pagine al kernel. Si usa con
/// `#[global_allocator]`.
pub struct Heap {
    busy: AtomicBool,
    small: UnsafeCell<Dlmalloc<Pages>>,
}

// SAFETY: a `small` si accede solo in `with`, uno alla volta.
unsafe impl Sync for Heap {}

impl Heap {
    #[must_use]
    #[expect(clippy::new_without_default, reason = "serve in una costante")]
    pub const fn new() -> Self {
        Self {
            busy: AtomicBool::new(false),
            small: UnsafeCell::new(Dlmalloc::new_with_allocator(Pages)),
        }
    }

    fn with<T>(&self, action: impl FnOnce(&mut Dlmalloc<Pages>) -> T) -> T {
        while self.busy.swap(true, Ordering::Acquire) {
            crate::yield_now();
            hint::spin_loop();
        }
        // SAFETY: `busy` garantisce che nessun altro usi lo stato fino alla fine dell'azione.
        let result = action(unsafe { &mut *self.small.get() });
        self.busy.store(false, Ordering::Release);
        result
    }

    /// Restituisce al kernel la memoria libera che il programma tiene per usarla di nuovo, dove intorno non c'è altro.
    pub fn release(&self) {
        // SAFETY: riguarda solo memoria che nessuno usa.
        self.with(|heap| unsafe { heap.trim(0) });
    }
}

// SAFETY: un blocco grande ha pagine proprie, e per gli altri `Dlmalloc` rispetta le stesse regole, con gli stessi
// parametri.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        match large(layout.size(), layout.align()) {
            Some(length) => map(length).map_or(ptr::null_mut(), NonNull::as_ptr),
            // SAFETY: garantito da chi chiama.
            None => self.with(|heap| unsafe { heap.malloc(layout.size(), layout.align()) }),
        }
    }

    unsafe fn dealloc(&self, start: *mut u8, layout: Layout) {
        match large(layout.size(), layout.align()) {
            // SAFETY: garantito da chi chiama.
            Some(length) => unsafe { shorten(start, length, 0) },
            // SAFETY: garantito da chi chiama.
            None => self.with(|heap| unsafe { heap.free(start, layout.size(), layout.align()) }),
        }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if large(layout.size(), layout.align()).is_some() {
            // Le pagine nuove sono già azzerate.
            // SAFETY: garantito da chi chiama.
            return unsafe { self.alloc(layout) };
        }
        // SAFETY: garantito da chi chiama.
        self.with(|heap| unsafe { heap.calloc(layout.size(), layout.align()) })
    }

    unsafe fn realloc(&self, start: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let (size, align) = (layout.size(), layout.align());
        match (large(size, align), large(new_size, align)) {
            (None, None) => {
                // SAFETY: garantito da chi chiama.
                return self.with(|heap| unsafe { heap.realloc(start, size, align, new_size) });
            }
            (Some(length), Some(rest)) if rest <= length => {
                // SAFETY: chi chiama rinuncia a ciò che supera la nuova dimensione.
                unsafe { shorten(start, length, rest) };
                return start;
            }
            _ => {}
        }
        // SAFETY: chi chiama garantisce che la nuova dimensione, con lo stesso allineamento, sia valida. I due blocchi
        // sono distinti e lunghi almeno quanto ciò che si copia, e il primo poi non serve più.
        unsafe {
            let new = self.alloc(Layout::from_size_align_unchecked(new_size, align));
            if !new.is_null() {
                start.copy_to_nonoverlapping(new, size.min(new_size));
                self.dealloc(start, layout);
            }
            new
        }
    }
}

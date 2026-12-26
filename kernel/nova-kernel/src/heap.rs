//! Heap del kernel.
//!
//! Cresce a blocchi in un intervallo virtuale riservato, fino a un limite. Quando il limite o la
//! memoria fisica finiscono, l'allocazione fallisce senza alterare quelle esistenti.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::{self, NonNull};

use linked_list_allocator::Heap;
use nova_hal::{Lock, PAGE_SIZE};

use crate::memory;

const GROWTH: u64 = 256 * 1024;
/// Limite dello heap: oltre, una perdita di memoria del kernel diventa un errore visibile.
pub(crate) const MAX_SIZE: u64 = 64 * 1024 * 1024;

struct KernelHeap(Lock<State>);

struct State {
    heap: Heap,
    /// Inizio dell'intervallo riservato, zero finché lo heap non è pronto.
    start: u64,
    size: u64,
}

#[global_allocator]
static HEAP: KernelHeap = KernelHeap(Lock::new(State {
    heap: Heap::empty(),
    start: 0,
    size: 0,
}));

/// Prepara lo heap in un intervallo virtuale di [`MAX_SIZE`] byte.
///
/// # Safety
///
/// L'intervallo deve essere riservato allo heap e non ancora mappato.
pub(crate) unsafe fn init(start: u64) {
    let mut state = HEAP.0.lock();
    assert!(state.start == 0, "heap già inizializzato");
    state.start = start;
    assert!(state.grow(GROWTH), "memoria insufficiente per lo heap");
}

/// Byte in uso e byte mappati.
pub(crate) fn usage() -> (usize, u64) {
    let state = HEAP.0.lock();
    (state.heap.used(), state.size)
}

impl State {
    /// Aggiunge almeno `length` byte. Restituisce falso se non è possibile.
    fn grow(&mut self, length: u64) -> bool {
        let Some(length) = length.checked_next_multiple_of(GROWTH) else {
            return false;
        };
        if self.start == 0 || length > MAX_SIZE - self.size {
            return false;
        }
        let end = self.start + self.size;
        // Ordine dei blocchi: prima lo heap, poi la memoria. Il codice di `memory` non alloca.
        if memory::map_new(end, length).is_err() {
            return false;
        }
        // SAFETY: l'intervallo è riservato allo heap, appena mappato in scrittura e contiguo alla
        // parte già in uso. La lunghezza supera il minimo richiesto dalla libreria.
        unsafe {
            if self.size == 0 {
                self.heap.init(end as *mut u8, length as usize);
            } else {
                self.heap.extend(length as usize);
            }
        }
        self.size += length;
        true
    }
}

// SAFETY: la libreria restituisce blocchi separati, con dimensione e allineamento richiesti; il
// blocco esclude accessi contemporanei. Nessuna funzione va in panic.
unsafe impl GlobalAlloc for KernelHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let mut state = self.0.lock();
        if let Ok(block) = state.heap.allocate_first_fit(layout) {
            return block.as_ptr();
        }
        // Lo spazio in più copre allineamento e dati di servizio della libreria.
        let needed = (layout.size() as u64)
            .checked_add(layout.align() as u64)
            .and_then(|size| size.checked_add(PAGE_SIZE));
        if !needed.is_some_and(|needed| state.grow(needed)) {
            return ptr::null_mut();
        }
        state
            .heap
            .allocate_first_fit(layout)
            .map_or(ptr::null_mut(), NonNull::as_ptr)
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if let Some(block) = NonNull::new(block) {
            // SAFETY: chi chiama restituisce un blocco ottenuto da `alloc` con lo stesso formato.
            unsafe { self.0.lock().heap.deallocate(block, layout) };
        }
    }
}

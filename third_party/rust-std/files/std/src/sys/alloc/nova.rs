use nova_rt::heap::Heap;

use crate::alloc::{GlobalAlloc, Layout};

static HEAP: Heap = Heap::new();

/// Vedere [`crate::os::nova::release_memory`].
pub fn release() {
    HEAP.release();
}

#[inline]
pub unsafe fn alloc(layout: Layout) -> *mut u8 {
    // SAFETY: garantito da chi chiama, qui e nelle funzioni che seguono.
    unsafe { HEAP.alloc(layout) }
}

#[inline]
pub unsafe fn alloc_zeroed(layout: Layout) -> *mut u8 {
    unsafe { HEAP.alloc_zeroed(layout) }
}

#[inline]
pub unsafe fn dealloc(ptr: *mut u8, layout: Layout) {
    unsafe { HEAP.dealloc(ptr, layout) }
}

#[inline]
pub unsafe fn realloc(ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    unsafe { HEAP.realloc(ptr, layout, new_size) }
}

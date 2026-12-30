//! Dati propri di ogni thread.
//!
//! Un registro del processore (`fs` su x86-64, `tpidr_el0` su ARM64) indica una tabella di puntatori, che ogni thread prepara prima di eseguire altro
//! codice. Le chiavi non si riutilizzano: sono poche e note alla compilazione.

use crate::alloc::{GlobalAlloc, Layout, System};
use crate::arch::asm;
use crate::ptr;
use crate::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use crate::sync::atomic::{Atomic, AtomicPtr, AtomicUsize};

pub type Key = usize;
type Destructor = unsafe extern "C" fn(*mut u8);

const COUNT: usize = 512;
const TABLE: Layout = Layout::new::<[*mut u8; COUNT]>();

/// Lo zero indica una chiave non ancora creata.
static NEXT_KEY: Atomic<usize> = AtomicUsize::new(1);
static DESTRUCTORS: [Atomic<*mut ()>; COUNT] = [const { AtomicPtr::new(ptr::null_mut()) }; COUNT];

/// Prepara la tabella del thread corrente.
///
/// # Safety
///
/// Va chiamata una sola volta per thread, prima di ogni altra funzione della libreria.
pub(crate) unsafe fn init_thread() {
    // SAFETY: la dimensione non è zero.
    let table = unsafe { System.alloc_zeroed(TABLE) };
    // SAFETY: la tabella resta valida fino a `end_thread`, e solo questo modulo usa il registro.
    if table.is_null() || unsafe { nova_rt::thread::set_pointer(table) }.is_err() {
        rtabort!("no memory for thread local storage");
    }
    // Il primo posto non è una chiave: serve a ritrovare la tabella.
    // SAFETY: il registro indica la tabella.
    unsafe { set(0, table) };
}

/// Elimina i dati del thread corrente.
///
/// # Safety
///
/// Il thread non deve più usarne.
pub(crate) unsafe fn end_thread() {
    // Eliminare un dato può crearne altri: si riprova alcune volte, come negli altri sistemi.
    for _ in 0..5 {
        let mut any = false;
        for key in 1..NEXT_KEY.load(Acquire).min(COUNT) {
            // SAFETY: la chiave esiste.
            let value = unsafe { get(key) };
            let destructor = DESTRUCTORS[key].load(Acquire);
            if value.is_null() || destructor.is_null() {
                continue;
            }
            any = true;
            // SAFETY: la tabella contiene solo funzioni registrate da `create`, che si aspettano il
            // valore appena tolto.
            unsafe {
                set(key, ptr::null_mut());
                crate::mem::transmute::<*mut (), Destructor>(destructor)(value);
            }
        }
        if !any {
            break;
        }
    }
    crate::rt::thread_cleanup();
    // SAFETY: nessuno usa più la tabella, che `init_thread` ha ottenuto dallo stesso allocatore.
    unsafe { System.dealloc(get(0), TABLE) };
}

pub fn create(destructor: Option<Destructor>) -> Key {
    let key = NEXT_KEY.fetch_add(1, Relaxed);
    if key >= COUNT {
        rtabort!("too many thread local keys");
    }
    if let Some(destructor) = destructor {
        DESTRUCTORS[key].store(destructor as *mut (), Release);
    }
    key
}

/// # Safety
///
/// La chiave deve provenire da [`create`].
#[inline]
pub unsafe fn set(key: Key, value: *mut u8) {
    // SAFETY: `create` limita le chiavi ai posti della tabella.
    #[cfg(target_arch = "x86_64")]
    unsafe { asm!("mov qword ptr fs:[{} * 8], {}", in(reg) key, in(reg) value, options(nostack)) };
    #[cfg(target_arch = "aarch64")]
    // SAFETY: come sopra.
    unsafe {
        asm!(
            "mrs {table}, tpidr_el0",
            "str {value}, [{table}, {key}, lsl #3]",
            table = out(reg) _,
            key = in(reg) key,
            value = in(reg) value,
            options(nostack, preserves_flags)
        );
    };
}

/// # Safety
///
/// Come [`set`].
#[inline]
pub unsafe fn get(key: Key) -> *mut u8 {
    let value: *mut u8;
    // SAFETY: come sopra.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        asm!("mov {}, qword ptr fs:[{} * 8]", out(reg) value, in(reg) key, options(nostack, readonly));
    }
    #[cfg(target_arch = "aarch64")]
    // SAFETY: come sopra.
    unsafe {
        asm!(
            "mrs {value}, tpidr_el0",
            "ldr {value}, [{value}, {key}, lsl #3]",
            value = out(reg) value,
            key = in(reg) key,
            options(nostack, readonly, preserves_flags)
        );
    }
    value
}

/// Il posto resta occupato: accade solo se due thread creano insieme la stessa chiave.
pub unsafe fn destroy(_: Key) {}

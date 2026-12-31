//! Accesso esclusivo ai dati condivisi del kernel.

use core::cell::UnsafeCell;
use core::hint;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};

use crate::{disable_interrupts, restore_interrupts};

/// Blocco con attesa attiva. Gli interrupt restano disabilitati finché il dato è in uso, così un
/// gestore non può attendere un blocco già preso dal codice che ha interrotto.
///
/// Va tenuto per poco tempo. Prenderlo due volte dallo stesso codice blocca il processore.
pub struct Lock<T> {
    taken: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: il valore si raggiunge solo tramite `Guard`, che esiste una alla volta.
unsafe impl<T: Send> Sync for Lock<T> {}

impl<T> Lock<T> {
    pub const fn new(value: T) -> Self {
        Self {
            taken: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    pub fn lock(&self) -> Guard<'_, T> {
        let enabled = disable_interrupts();
        while self
            .taken
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            // Chi tiene il blocco può attendere una risposta da questo processore.
            crate::arch::serve_requests();
            hint::spin_loop();
        }
        Guard {
            lock: self,
            enabled,
            not_send: core::marker::PhantomData,
        }
    }
}

impl<T> Lock<T> {
    /// Il dato, quando nessun altro può raggiungerlo: non serve bloccare nulla.
    pub fn get_mut(&mut self) -> &mut T {
        self.value.get_mut()
    }

    /// Libera il blocco al posto di un [`Guard`] eliminato con `mem::forget`, senza cambiare lo
    /// stato degli interrupt. Serve quando chi prende il blocco e chi lo libera sono thread
    /// diversi, durante un cambio di contesto.
    ///
    /// # Safety
    ///
    /// Il blocco deve essere in uso da questo processore e nessuno deve più accedere al dato tramite
    /// il `Guard` abbandonato.
    pub unsafe fn release(&self) {
        self.taken.store(false, Ordering::Release);
    }
}

/// Accesso al dato; il blocco si libera quando il valore viene eliminato.
pub struct Guard<'a, T> {
    lock: &'a Lock<T>,
    /// Stato degli interrupt da ripristinare.
    enabled: bool,
    /// Lo stato appartiene al processore corrente: il valore non può cambiare thread.
    not_send: core::marker::PhantomData<*mut ()>,
}

impl<T> Deref for Guard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: finché esiste questo valore nessun altro accede al dato.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: come sopra, e il riferimento esclusivo a `self` impedisce altri accessi.
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        self.lock.taken.store(false, Ordering::Release);
        restore_interrupts(self.enabled);
    }
}

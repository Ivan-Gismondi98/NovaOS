//! Memoria condivisa tra programmi e con i dispositivi.

use core::arch::asm;
use core::ptr::{self, NonNull};
use core::sync::atomic::{AtomicU32, Ordering};

use nova_abi::{Call, CallError};

use crate::ipc::{Handle, simple};
use crate::{call, unmap};

/// Memoria che si può consegnare ad altri. I diritti `READ` e `WRITE` dell'handle dicono che cosa se
/// ne può fare.
#[derive(Debug)]
pub struct SharedMemory(pub Handle);

impl SharedMemory {
    /// Crea memoria azzerata. `length` è in byte, multiplo di 4096, al massimo
    /// [`nova_abi::MAX_SHARED_MEMORY`].
    pub fn new(length: usize) -> Result<Self, CallError> {
        let number = simple(Call::CreateMemory, length as u64, 0)?;
        Handle::from_raw(number).map(Self).ok_or(CallError::Handle)
    }

    /// Rende accessibile tutta la memoria, anche per scriverla con `write`.
    pub fn map(&self, write: bool) -> Result<Mapping, CallError> {
        let mut length = 0_u64;
        let target = ptr::from_mut(&mut length).addr() as u64;
        let arguments = [self.0.raw(), write.into(), target];
        // SAFETY: il kernel aggiunge memoria e scrive soltanto in `length`.
        let address = unsafe { call(Call::MapMemory as u64, arguments) }?;
        let start = NonNull::new(ptr::with_exposed_provenance_mut(address as usize));
        Ok(Mapping {
            start: start.ok_or(CallError::Memory)?,
            length: length as usize,
            write,
        })
    }
}

/// Memoria condivisa accessibile al programma, finché esiste questo valore.
///
/// Gli altri possono modificarla in ogni momento: si copia fuori **prima** di controllarne il
/// contenuto, e non se ne ottengono mai riferimenti.
#[derive(Debug)]
pub struct Mapping {
    start: NonNull<u8>,
    length: usize,
    write: bool,
}

// SAFETY: la memoria appartiene al processo, non al thread che l'ha chiesta.
unsafe impl Send for Mapping {}

impl Mapping {
    #[must_use]
    pub fn start(&self) -> NonNull<u8> {
        self.start
    }

    #[must_use]
    pub fn length(&self) -> usize {
        self.length
    }

    #[must_use]
    pub fn is_writable(&self) -> bool {
        self.write
    }

    fn check(&self, offset: usize, length: usize) {
        assert!(
            offset
                .checked_add(length)
                .is_some_and(|end| end <= self.length),
            "memoria condivisa fuori dai limiti"
        );
    }

    fn counter(&self, offset: usize) -> &AtomicU32 {
        self.check(offset, size_of::<u32>());
        assert!(offset.is_multiple_of(4), "contatore non allineato");
        let counter = self.start.as_ptr().wrapping_add(offset).cast();
        // SAFETY: limiti e allineamento sono controllati e la memoria resta mappata finché esiste
        // `self`. Un valore atomico può cambiare per mano di altri.
        unsafe { AtomicU32::from_ptr(counter) }
    }

    /// Legge un contatore condiviso. Ciò che l'altra parte ha scritto prima di [`Self::store`] diventa
    /// visibile.
    ///
    /// # Panics
    ///
    /// Se supera i limiti o `offset` non è un multiplo di 4.
    #[must_use]
    pub fn load(&self, offset: usize) -> u32 {
        self.counter(offset).load(Ordering::Acquire)
    }

    /// Scrive un contatore condiviso, dopo tutto ciò che lo precede.
    ///
    /// # Panics
    ///
    /// Come [`Self::load`], e se la memoria è in sola lettura.
    pub fn store(&self, offset: usize, value: u32) {
        assert!(self.write, "memoria condivisa in sola lettura");
        self.counter(offset).store(value, Ordering::Release);
    }

    /// Copia fuori una parte della memoria.
    ///
    /// # Panics
    ///
    /// Se la parte supera i limiti.
    pub fn read(&self, offset: usize, target: &mut [u8]) {
        self.check(offset, target.len());
        let source = self.start.as_ptr().wrapping_add(offset);
        // SAFETY: `check` garantisce i limiti e la memoria resta mappata finché esiste `self`.
        unsafe { copy(source, target.as_mut_ptr(), target.len()) };
    }

    /// Copia dati nella memoria.
    ///
    /// # Panics
    ///
    /// Se la parte supera i limiti o se la memoria è in sola lettura.
    pub fn write(&self, offset: usize, source: &[u8]) {
        assert!(self.write, "memoria condivisa in sola lettura");
        self.check(offset, source.len());
        let target = self.start.as_ptr().wrapping_add(offset);
        // SAFETY: come in `read`; la memoria è scrivibile.
        unsafe { copy(source.as_ptr(), target, source.len()) };
    }
}

/// Copia memoria che un altro processo può modificare nello stesso momento: il risultato è allora un miscuglio
/// dei due contenuti.
///
/// # Safety
///
/// `source` deve essere leggibile e `target` scrivibile per `length` byte, senza sovrapporsi.
unsafe fn copy(source: *const u8, target: *mut u8, length: usize) {
    // SAFETY: garantito da chi chiama. Per il compilatore è un'operazione unica e opaca, quindi una modifica
    // contemporanea non rende indefinito il comportamento del programma.
    unsafe {
        asm!(
            "rep movsq",
            "mov ecx, {rest:e}",
            "rep movsb",
            rest = in(reg) length % 8,
            inout("rcx") length / 8 => _,
            inout("rsi") source => _,
            inout("rdi") target => _,
            options(nostack, preserves_flags)
        );
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: gli accessi passano solo da questo valore o da puntatori che non lo superano.
        // Un errore lascerebbe soltanto la memoria mappata.
        let _ = unsafe { unmap(self.start, self.length) };
    }
}

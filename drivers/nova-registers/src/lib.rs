//! Registri dei dispositivi e memoria condivisa con loro.
//!
//! Il crate non dipende dal sistema: riceve memoria già accessibile.

#![no_std]

use core::marker::PhantomData;
use core::ptr::NonNull;

/// Valori che un registro può contenere.
pub trait Word: Copy + private::Sealed {}

mod private {
    pub trait Sealed {}
}

macro_rules! words {
    ($($word:ty)*) => {
        $(
            impl private::Sealed for $word {}
            impl Word for $word {}
        )*
    };
}

words!(u8 u16 u32);

/// Memoria condivisa con il dispositivo, letta e scritta senza che il compilatore ometta o unisca
/// gli accessi. Uscire dai limiti provoca un panic.
#[derive(Clone, Copy, Debug)]
pub struct Registers {
    start: NonNull<u8>,
    length: usize,
    // Appartiene a chi ha mappato la memoria, quindi non passa ad altri thread.
    _marker: PhantomData<*mut u8>,
}

impl Registers {
    /// # Safety
    ///
    /// `length` byte da `start` devono essere accessibili finché esiste una copia del valore, e
    /// nessun riferimento Rust può indicarli.
    ///
    /// # Panics
    ///
    /// Se `start` non è multiplo di 16.
    #[must_use]
    pub unsafe fn new(start: NonNull<u8>, length: usize) -> Self {
        assert!(
            start.addr().get().is_multiple_of(16),
            "inizio non allineato"
        );
        Self {
            start,
            length,
            _marker: PhantomData,
        }
    }

    #[must_use]
    pub fn length(&self) -> usize {
        self.length
    }

    /// Parte dei registri, o `None` se esce dai limiti o non è allineata.
    #[must_use]
    pub fn part(&self, offset: usize, length: usize) -> Option<Self> {
        let end = offset.checked_add(length)?;
        if end > self.length || !offset.is_multiple_of(16) {
            return None;
        }
        // SAFETY: la parte è contenuta nell'insieme, che resta accessibile altrettanto a lungo.
        Some(unsafe { Self::new(self.start.add(offset), length) })
    }

    fn pointer<T: Word>(&self, offset: usize) -> *mut T {
        let end = offset.checked_add(size_of::<T>());
        assert!(
            end.is_some_and(|end| end <= self.length) && offset.is_multiple_of(size_of::<T>()),
            "registro {offset:#x} fuori dai limiti"
        );
        self.start.as_ptr().wrapping_add(offset).cast()
    }

    #[must_use]
    pub fn read<T: Word>(&self, offset: usize) -> T {
        // SAFETY: `pointer` controlla limiti e allineamento; ogni valore di `T` è valido.
        unsafe { self.pointer::<T>(offset).read_volatile() }
    }

    pub fn write<T: Word>(&self, offset: usize, value: T) {
        // SAFETY: come in `read`.
        unsafe { self.pointer::<T>(offset).write_volatile(value) }
    }

    /// Legge 64 bit in due parti. Il valore è coerente solo se il dispositivo non lo cambia nel frattempo.
    #[must_use]
    pub fn read_u64(&self, offset: usize) -> u64 {
        u64::from(self.read::<u32>(offset)) | u64::from(self.read::<u32>(offset + 4)) << 32
    }

    /// Copia fuori una parte della memoria. `offset` è un multiplo di 4.
    pub fn read_bytes(&self, offset: usize, target: &mut [u8]) {
        let (words, rest) = target.as_chunks_mut::<4>();
        let done = offset + words.len() * 4;
        for (index, word) in words.iter_mut().enumerate() {
            *word = self.read::<u32>(offset + index * 4).to_ne_bytes();
        }
        for (index, byte) in rest.iter_mut().enumerate() {
            *byte = self.read(done + index);
        }
    }

    /// Copia dati nella memoria. `offset` è un multiplo di 4.
    pub fn write_bytes(&self, offset: usize, source: &[u8]) {
        let (words, rest) = source.as_chunks::<4>();
        let done = offset + words.len() * 4;
        for (index, word) in words.iter().enumerate() {
            self.write(offset + index * 4, u32::from_ne_bytes(*word));
        }
        for (index, byte) in rest.iter().enumerate() {
            self.write(done + index, *byte);
        }
    }

    /// Scrive 64 bit in due parti, prima quella bassa. VirtIO e NVMe lo consentono.
    pub fn write_u64(&self, offset: usize, value: u64) {
        self.write(offset, value as u32);
        self.write(offset + 4, (value >> 32) as u32);
    }
}

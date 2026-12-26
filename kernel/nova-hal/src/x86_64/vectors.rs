//! Registri vettoriali e in virgola mobile dei programmi. Il kernel non li usa, quindi restano intatti
//! durante chiamate e interrupt: basta salvarli quando il processore passa a un altro thread.

use core::arch::asm;

/// Registri x87, MMX e SSE di un thread. Quelli introdotti da AVX restano vietati ai programmi, vedere
/// [`super::enable_protections`].
#[derive(Clone, Copy)]
#[repr(C, align(16))]
pub struct VectorState([u8; Self::SIZE]);

impl VectorState {
    const SIZE: usize = 512;

    /// Valori con cui parte un programma: registri a zero ed errori di calcolo ignorati, come prevede
    /// la convenzione System V.
    pub const INITIAL: Self = {
        let mut bytes = [0; Self::SIZE];
        // Configurazione dell'unità x87: 0x037f.
        bytes[0] = 0x7f;
        bytes[1] = 0x03;
        // Configurazione dell'unità SSE: 0x1f80.
        bytes[24] = 0x80;
        bytes[25] = 0x1f;
        Self(bytes)
    };

    /// Copia i registri del processore corrente.
    pub fn save(&mut self) {
        // SAFETY: l'area ha dimensione e allineamento richiesti.
        unsafe {
            asm!("fxsave64 [{}]", in(reg) &raw mut self.0, options(nostack, preserves_flags))
        };
    }

    /// Carica i registri nel processore corrente.
    pub fn restore(&self) {
        // Su alcuni processori AMD `fxrstor` non tocca l'indirizzo dell'ultimo calcolo x87, che
        // resterebbe visibile al programma successivo: un calcolo qualunque lo sostituisce. Prima si
        // cancella un eventuale errore in sospeso, che altrimenti comparirebbe qui.
        let zero = 0_u32;
        // SAFETY: l'area contiene valori scritti da `save` oppure quelli iniziali, sempre accettati dal
        // processore. Il kernel non usa questi registri.
        unsafe {
            asm!(
                "fnclex",
                "emms",
                "fild dword ptr [{zero}]",
                "fxrstor64 [{state}]",
                zero = in(reg) &raw const zero,
                state = in(reg) &raw const self.0,
                options(readonly, nostack, preserves_flags)
            );
        }
    }
}

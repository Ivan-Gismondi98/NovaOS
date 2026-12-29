//! Controlli validi anche durante l'esecuzione speculativa.
//!
//! Un processore può eseguire in anticipo le istruzioni dopo un confronto, prima di sapere se il
//! confronto riesce. Annulla poi i risultati, ma non le tracce lasciate nella cache: da quelle un
//! programma può ricostruire dati del kernel (Spectre, variante 1). Queste funzioni vanno usate
//! dopo il normale controllo di un valore scelto da un programma.

#![no_std]

use core::arch::asm;

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
compile_error!("nova-speculation supporta solo x86-64 e ARM64");

/// Restituisce `index` se è minore di `length`, altrimenti zero, senza salti da prevedere: un indice
/// errato non raggiunge altra memoria nemmeno in anticipo.
///
/// Non sostituisce il controllo, che deve rifiutare gli indici errati.
#[must_use]
#[inline(always)]
pub fn confine(index: usize, length: usize) -> usize {
    let mask: usize;
    // SAFETY: calcola soltanto con i registri. In assembly il compilatore non può ricavare che il
    // risultato è superfluo, come farebbe dopo il controllo.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        asm!(
            "cmp {index}, {length}",
            "sbb {mask}, {mask}",
            index = in(reg) index,
            length = in(reg) length,
            mask = out(reg) mask,
            options(pure, nomem, nostack)
        );
    }
    // SAFETY: come sopra. L'ultima istruzione impedisce di prevedere il valore della maschera.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        asm!(
            "cmp {index}, {length}",
            "sbc {mask}, xzr, xzr",
            "csdb",
            index = in(reg) index,
            length = in(reg) length,
            mask = out(reg) mask,
            options(pure, nomem, nostack)
        );
    }
    index & mask
}

/// Attende l'esito di tutti i confronti precedenti: ciò che segue non viene eseguito in anticipo.
#[inline(always)]
pub fn barrier() {
    // SAFETY: l'istruzione, presente su ogni processore a 64 bit, ordina soltanto l'esecuzione. Senza
    // `nomem` il compilatore non sposta gli accessi alla memoria oltre questo punto.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        asm!("lfence", options(nostack, preserves_flags));
    }
    // SAFETY: come sopra.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        asm!("dsb nsh", "isb", options(nostack, preserves_flags));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_valid_indexes_survive() {
        for (index, length, expected) in [
            (0, 0, 0),
            (0, 1, 0),
            (4, 5, 4),
            (5, 5, 0),
            (6, 5, 0),
            (usize::MAX, 5, 0),
            (usize::MAX - 1, usize::MAX, usize::MAX - 1),
            (1 << 63, 1 << 62, 0),
        ] {
            assert_eq!(confine(index, length), expected, "{index} di {length}");
        }
        barrier();
    }
}

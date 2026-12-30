//! Istruzioni AES-NI. I registri vettoriali usati sono sempre dichiarati: dove il compilatore li usa, li salva.

use core::arch::asm;
use core::arch::x86_64::__cpuid;

use crate::{Block, KEYS, TOGETHER};

pub(crate) fn is_available() -> bool {
    const AES: u32 = 1 << 25;
    __cpuid(1).ecx & AES != 0
}

/// `SubWord` di FIPS 197.
pub(crate) fn substitute(word: u32) -> u32 {
    let result;
    // SAFETY: [`is_available`] è vero, perché lo controlla `Aes256::new`. Non usa memoria.
    unsafe {
        asm!(
            "movd xmm0, {word:e}",
            "pshufd xmm0, xmm0, 0",
            "aeskeygenassist xmm0, xmm0, 0",
            "movd {result:e}, xmm0",
            word = in(reg) word,
            result = lateout(reg) result,
            out("xmm0") _,
            options(nomem, nostack, preserves_flags),
        );
    }
    result
}

/// Adatta una chiave alla decifrazione.
pub(crate) fn invert(key: &mut Block) {
    // SAFETY: come in [`substitute`]. L'indirizzo è quello di 16 byte modificabili, senza allineamento richiesto.
    unsafe {
        asm!(
            "movdqu xmm0, [{key}]",
            "aesimc xmm0, xmm0",
            "movdqu [{key}], xmm0",
            key = in(reg) key,
            out("xmm0") _,
            options(nostack, preserves_flags),
        );
    }
}

macro_rules! transform {
    ($name:ident, $round:literal, $last:literal) => {
        pub(crate) fn $name(keys: &[Block; KEYS], blocks: &mut [Block; TOGETHER]) {
            // SAFETY: come in [`substitute`]. Legge le 15 chiavi, una a ogni passo, e modifica gli 8 blocchi.
            unsafe {
                asm!(
                    "movdqu xmm8, [{keys}]",
                    ".irp n, 0, 1, 2, 3, 4, 5, 6, 7",
                    "movdqu xmm\\n, [{blocks} + 16 * \\n]",
                    "pxor xmm\\n, xmm8",
                    ".endr",
                    "2:",
                    "add {keys}, 16",
                    "movdqu xmm8, [{keys}]",
                    ".irp n, 0, 1, 2, 3, 4, 5, 6, 7",
                    concat!($round, " xmm\\n, xmm8"),
                    ".endr",
                    "dec {rounds:e}",
                    "jnz 2b",
                    "movdqu xmm8, [{keys} + 16]",
                    ".irp n, 0, 1, 2, 3, 4, 5, 6, 7",
                    concat!($last, " xmm\\n, xmm8"),
                    "movdqu [{blocks} + 16 * \\n], xmm\\n",
                    ".endr",
                    // Non lascia in un registro una chiave o un dato in chiaro.
                    ".irp n, 0, 1, 2, 3, 4, 5, 6, 7, 8",
                    "pxor xmm\\n, xmm\\n",
                    ".endr",
                    keys = inout(reg) keys => _,
                    blocks = in(reg) blocks,
                    rounds = inout(reg) KEYS - 2 => _,
                    out("xmm0") _,
                    out("xmm1") _,
                    out("xmm2") _,
                    out("xmm3") _,
                    out("xmm4") _,
                    out("xmm5") _,
                    out("xmm6") _,
                    out("xmm7") _,
                    out("xmm8") _,
                    options(nostack),
                );
            }
        }
    };
}

transform!(encrypt, "aesenc", "aesenclast");
transform!(decrypt, "aesdec", "aesdeclast");

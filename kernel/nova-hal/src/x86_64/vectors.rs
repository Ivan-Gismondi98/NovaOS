//! Registri vettoriali e in virgola mobile dei programmi. Il kernel non li usa, quindi restano intatti
//! durante chiamate e interrupt: basta salvarli quando il processore passa a un altro thread.
//!
//! I registri di AVX si aggiungono solo se tutti i processori li hanno e nessuno lascia leggere quelli di un
//! altro programma. Quelli di AVX-512 e AMX restano vietati.

use core::arch::asm;
use core::arch::x86_64::{__cpuid, __cpuid_count};
use core::sync::atomic::{AtomicU8, Ordering};

/// Parti dello stato che il kernel salva: x87, SSE e metà superiore dei registri AVX.
const COMPONENTS: u32 = 0b111;

const UNKNOWN: u8 = 0;
const BASIC: u8 = 1;
const WIDE: u8 = 2;
/// Uguale per tutti i processori, perché un programma può passare dall'uno all'altro.
static REGISTERS: AtomicU8 = AtomicU8::new(UNKNOWN);

/// Nome delle istruzioni di [`has_wide_vectors`], da mostrare all'avvio.
pub const WIDE_VECTORS: Option<&str> = Some("AVX");

/// Vero se i programmi possono usare le istruzioni AVX.
#[must_use]
pub fn has_wide_vectors() -> bool {
    REGISTERS.load(Ordering::Relaxed) == WIDE
}

/// Il processore ha i registri AVX e li salva dove [`VectorState`] si aspetta.
fn is_supported() -> bool {
    const SAVE: u32 = 1 << 26;
    const WIDE_VECTORS: u32 = 1 << 28;
    const STATES: u32 = 0xd;
    if __cpuid(0).eax < STATES || __cpuid(1).ecx & (SAVE | WIDE_VECTORS) != SAVE | WIDE_VECTORS {
        return false;
    }
    let upper = __cpuid_count(STATES, 2);
    __cpuid_count(STATES, 0).eax & COMPONENTS == COMPONENTS
        && (upper.ebx, upper.eax) == (576, VectorState::SIZE as u32 - 576)
}

/// Permette ai programmi di usare AVX su questo processore, se `is_safe`. Il primo decide per tutti.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati e nessun programma deve essere mai stato eseguito da questo
/// processore.
///
/// # Panics
///
/// Se il primo processore ha AVX e questo non può usarlo.
pub(super) unsafe fn enable(is_safe: bool) {
    const EXTENDED_STATE: u64 = 1 << 18;
    let is_wide = is_safe && is_supported();
    let registers = if is_wide { WIDE } else { BASIC };
    match REGISTERS.compare_exchange(UNKNOWN, registers, Ordering::Relaxed, Ordering::Relaxed) {
        Err(WIDE) => assert!(is_wide, "processori con registri diversi"),
        Err(_) => return,
        Ok(_) if !is_wide => return,
        Ok(_) => {}
    }
    // SAFETY: il processore dichiara le istruzioni e le tre parti. Il kernel non usa questi registri.
    unsafe {
        asm!(
            "mov {value}, cr4",
            "or {value}, {bit}",
            "mov cr4, {value}",
            "xsetbv",
            value = out(reg) _,
            bit = in(reg) EXTENDED_STATE,
            in("ecx") 0,
            in("eax") COMPONENTS,
            in("edx") 0,
            options(nostack)
        );
    }
}

/// Registri x87, MMX, SSE e, se permessi, AVX di un thread.
///
/// I primi 512 byte sono nel formato di `fxsave64`, che `xsave64` continua con 64 byte di descrizione e i
/// 256 delle metà superiori dei registri AVX.
#[derive(Clone, Copy)]
#[repr(C, align(64))]
pub struct VectorState([u8; Self::SIZE]);

impl VectorState {
    const SIZE: usize = 832;

    /// Valori con cui parte un programma: registri a zero ed errori di calcolo ignorati, come prevede
    /// la convenzione System V.
    pub const INITIAL: Self = {
        // La descrizione vuota indica che anche AVX parte da zero.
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
        let area = &raw mut self.0;
        if has_wide_vectors() {
            // SAFETY: l'area ha dimensione e allineamento richiesti, e le parti sono attive.
            unsafe {
                asm!("xsave64 [{}]", in(reg) area, in("eax") COMPONENTS, in("edx") 0, options(nostack, preserves_flags));
            }
        } else {
            // SAFETY: come sopra.
            unsafe { asm!("fxsave64 [{}]", in(reg) area, options(nostack, preserves_flags)) };
        }
    }

    /// Carica i registri nel processore corrente.
    pub fn restore(&self) {
        // Su alcuni processori AMD `fxrstor` non tocca l'indirizzo dell'ultimo calcolo x87, che
        // resterebbe visibile al programma successivo: un calcolo qualunque lo sostituisce. Prima si
        // cancella un eventuale errore in sospeso, che altrimenti comparirebbe qui.
        let zero = 0_u32;
        // SAFETY: il kernel non usa questi registri.
        unsafe {
            asm!(
                "fnclex",
                "emms",
                "fild dword ptr [{zero}]",
                zero = in(reg) &raw const zero,
                options(readonly, nostack, preserves_flags)
            );
        }
        let area = &raw const self.0;
        if has_wide_vectors() {
            // SAFETY: l'area contiene valori scritti da `save` oppure quelli iniziali, sempre accettati dal
            // processore.
            unsafe {
                asm!("xrstor64 [{}]", in(reg) area, in("eax") COMPONENTS, in("edx") 0, options(readonly, nostack, preserves_flags));
            }
        } else {
            // SAFETY: come sopra.
            unsafe {
                asm!("fxrstor64 [{}]", in(reg) area, options(readonly, nostack, preserves_flags));
            }
        }
    }
}

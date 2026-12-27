//! Registri vettoriali e in virgola mobile: ogni thread deve ritrovare i propri e mai quelli di altri.
//!
//! Questo programma è compilato senza istruzioni vettoriali, quindi il compilatore non tocca i registri.

use core::arch::asm;
use core::arch::x86_64::__cpuid;
use core::time::Duration;

/// Area scritta da `fxsave64`.
#[repr(C, align(16))]
struct State([u64; 64]);

/// Parole con i registri x87, MMX e SSE. Prima ci sono configurazione e ultimo calcolo, dopo parti
/// riservate.
const REGISTERS: core::ops::Range<usize> = 4..52;
/// Configurazione iniziale delle unità x87 e SSE, nelle parole 0 e 3.
const CONTROL: u64 = 0x037f;
const SSE_CONTROL: u64 = 0x1f80;
/// Durata della prova: decine di turni.
const DURATION: Duration = Duration::from_millis(300);

fn save() -> State {
    let mut state = State([0; 64]);
    // SAFETY: l'area ha dimensione e allineamento richiesti.
    unsafe { asm!("fxsave64 [{}]", in(reg) &raw mut state.0) };
    state
}

/// Metà superiori dei registri AVX, nel formato di `xsave64`.
#[repr(C, align(64))]
struct Upper([u64; 104]);

impl Upper {
    /// Parte dello stato e parole che la descrivono e la contengono.
    const COMPONENT: u32 = 0b100;
    const PRESENT: usize = 64;
    const REGISTERS: core::ops::Range<usize> = 72..104;

    /// Se il kernel non permette AVX, l'istruzione terminerebbe il programma.
    fn are_allowed() -> bool {
        __cpuid(1).ecx & 1 << 27 != 0
    }

    fn save() -> Self {
        let mut state = Self([0; 104]);
        // SAFETY: l'area ha dimensione e allineamento richiesti.
        unsafe {
            asm!("xsave64 [{}]", in(reg) &raw mut state.0, in("eax") Self::COMPONENT, in("edx") 0);
        }
        state
    }

    fn fill(seed: u64) -> Self {
        let mut state = Self([0; 104]);
        state.0[Self::PRESENT] = Self::COMPONENT.into();
        for (index, word) in state.0[Self::REGISTERS].iter_mut().enumerate() {
            *word = (seed << 32 | (index as u64 + 100)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
        // SAFETY: l'area descrive solo questa parte.
        unsafe {
            asm!("xrstor64 [{}]", in(reg) &raw const state.0, in("eax") Self::COMPONENT, in("edx") 0);
        }
        state
    }
}

pub(crate) fn keep(seed: u64) {
    let is_wide = Upper::are_allowed();
    if is_wide {
        let upper = Upper::save();
        assert!(
            upper.0[Upper::REGISTERS] == [0; 32],
            "registri AVX di un altro"
        );
    }
    let state = save();
    assert!(state.0[0] == CONTROL, "configurazione x87 non iniziale");
    assert!(state.0[1..3] == [0; 2], "ultimo calcolo di un altro");
    assert!(
        state.0[3] as u32 == SSE_CONTROL as u32,
        "configurazione SSE non iniziale"
    );
    assert!(state.0[REGISTERS] == [0; 48], "registri di un altro");

    let mut wanted = State([0; 64]);
    // Tutti i registri x87 in uso; arrotondamento verso lo zero in entrambe le unità.
    wanted.0[0] = CONTROL | 0xc00 | 0xff << 32;
    wanted.0[3] = SSE_CONTROL | 0x6000;
    for (index, word) in wanted.0[REGISTERS].iter_mut().enumerate() {
        *word = (seed << 32 | (index as u64 + 1)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    for index in (REGISTERS.start + 1..REGISTERS.start + 16).step_by(2) {
        // I registri x87 occupano 10 byte su 16; gli altri sono riservati.
        wanted.0[index] &= 0xffff;
    }
    // SAFETY: i valori rispettano le parti riservate dell'area.
    unsafe { asm!("fxrstor64 [{}]", in(reg) &raw const wanted.0) };

    let upper = is_wide.then(|| Upper::fill(seed));

    let end = nova_rt::now() + DURATION;
    let mut round = 0_u32;
    while nova_rt::now() < end {
        for _ in 0..20_000 {
            core::hint::spin_loop();
        }
        match round % 4 {
            0 => nova_rt::yield_now(),
            1 => {
                let _ = nova_rt::sleep(Duration::from_micros(200));
            }
            _ => {}
        }
        round += 1;
        let state = save();
        assert!(state.0[0] == wanted.0[0], "configurazione x87 alterata");
        assert!(
            state.0[3] as u32 == wanted.0[3] as u32,
            "configurazione SSE alterata"
        );
        assert!(
            state.0[REGISTERS] == wanted.0[REGISTERS],
            "registri alterati"
        );
        if let Some(upper) = &upper {
            assert!(
                Upper::save().0[Upper::REGISTERS] == upper.0[Upper::REGISTERS],
                "registri AVX alterati"
            );
        }
    }
}

//! Registri vettoriali e in virgola mobile: ogni thread deve ritrovare i propri e mai quelli di altri.
//!
//! Questo programma è compilato senza istruzioni vettoriali, quindi il compilatore non tocca i registri.

use core::arch::asm;
use core::time::Duration;

/// I 32 registri da 128 bit, poi `FPCR` e `FPSR`.
#[derive(PartialEq)]
#[repr(C, align(16))]
struct State([u64; 66]);

const CONTROL: usize = 64;
const RESULTS: usize = 65;
/// Durata della prova: decine di turni.
const DURATION: Duration = Duration::from_millis(300);

fn save() -> State {
    let mut state = State([0; 66]);
    // SAFETY: l'area ha la dimensione dei registri.
    unsafe {
        asm!(
            ".arch_extension fp",
            ".arch_extension simd",
            "st1 {{v0.2d, v1.2d, v2.2d, v3.2d}}, [{area}], #64",
            "st1 {{v4.2d, v5.2d, v6.2d, v7.2d}}, [{area}], #64",
            "st1 {{v8.2d, v9.2d, v10.2d, v11.2d}}, [{area}], #64",
            "st1 {{v12.2d, v13.2d, v14.2d, v15.2d}}, [{area}], #64",
            "st1 {{v16.2d, v17.2d, v18.2d, v19.2d}}, [{area}], #64",
            "st1 {{v20.2d, v21.2d, v22.2d, v23.2d}}, [{area}], #64",
            "st1 {{v24.2d, v25.2d, v26.2d, v27.2d}}, [{area}], #64",
            "st1 {{v28.2d, v29.2d, v30.2d, v31.2d}}, [{area}], #64",
            "mrs {value}, fpcr",
            "str {value}, [{area}], #8",
            "mrs {value}, fpsr",
            "str {value}, [{area}]",
            ".arch_extension nosimd",
            ".arch_extension nofp",
            area = inout(reg) &raw mut state.0 => _,
            value = out(reg) _,
        );
    }
    state
}

fn load(state: &State) {
    // SAFETY: l'area ha la dimensione dei registri, che accettano qualunque valore.
    unsafe {
        asm!(
            ".arch_extension fp",
            ".arch_extension simd",
            "ld1 {{v0.2d, v1.2d, v2.2d, v3.2d}}, [{area}], #64",
            "ld1 {{v4.2d, v5.2d, v6.2d, v7.2d}}, [{area}], #64",
            "ld1 {{v8.2d, v9.2d, v10.2d, v11.2d}}, [{area}], #64",
            "ld1 {{v12.2d, v13.2d, v14.2d, v15.2d}}, [{area}], #64",
            "ld1 {{v16.2d, v17.2d, v18.2d, v19.2d}}, [{area}], #64",
            "ld1 {{v20.2d, v21.2d, v22.2d, v23.2d}}, [{area}], #64",
            "ld1 {{v24.2d, v25.2d, v26.2d, v27.2d}}, [{area}], #64",
            "ld1 {{v28.2d, v29.2d, v30.2d, v31.2d}}, [{area}], #64",
            "ldr {value}, [{area}], #8",
            "msr fpcr, {value}",
            "ldr {value}, [{area}]",
            "msr fpsr, {value}",
            ".arch_extension nosimd",
            ".arch_extension nofp",
            area = inout(reg) &raw const state.0 => _,
            value = out(reg) _,
        );
    }
}

pub(crate) fn keep(seed: u64) {
    assert!(save().0 == [0; 66], "registri di un altro");

    let mut wanted = State([0; 66]);
    for (index, word) in wanted.0[..CONTROL].iter_mut().enumerate() {
        *word = (seed << 32 | (index as u64 + 1)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    // Arrotondamento verso lo zero, e un esito diverso per ogni programma.
    wanted.0[CONTROL] = 0b11 << 22;
    wanted.0[RESULTS] = seed & 0b1_1111;
    load(&wanted);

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
        assert!(save() == wanted, "registri alterati");
    }
}

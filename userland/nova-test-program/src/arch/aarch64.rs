//! Prove con istruzioni di ARM64.

pub(crate) mod calls;
pub(crate) mod vectors;

use core::arch::{asm, naked_asm};

use nova_rt::Call;
use nova_rt::process::Outcome;

use crate::behavior::Behavior;
use crate::start;

/// Dove i programmi per Linux cercano le librerie.
pub(crate) const LIBRARIES: [&str; 2] = ["/lib", "/lib/aarch64-linux-gnu"];
/// Fine di una libreria eseguita come un programma: qui le istruzioni cominciano dall'inizio del file, compresa la
/// descrizione, quindi il processore ne esegue una non valida, come su Linux.
pub(crate) const LIBRARY_OUTCOME: Outcome = Outcome::Failed(0);
/// Numero dell'architettura nei file ELF.
pub(crate) const MACHINE: u16 = 183;
/// Istruzioni che escono con il codice 9: `mov w8, #0`, `mov w0, #9`, `svc #0x80`, `udf #0`.
pub(crate) const EXIT_CODE: [u8; 16] = [
    0x08, 0x00, 0x80, 0x52, 0x20, 0x01, 0x80, 0x52, 0x01, 0x10, 0x00, 0xd4, 0, 0, 0, 0,
];
/// Numeri degli errori, definiti dal processore: memoria vietata, da leggere o scrivere e da eseguire.
pub(crate) const MEMORY_ERROR: u8 = 0x24;
pub(crate) const EXECUTION_ERROR: u8 = 0x20;
/// Errore di [`halt`].
pub(crate) const HALT_ERROR: u8 = 0x01;
/// Errore dell'istruzione in [`calls::CODE`], se nessuno la riceve.
pub(crate) const CALL_ERROR: u8 = 0x15;

/// Il kernel passa tre argomenti e azzera gli altri registri. Il quarto argomento di `start`
/// riunisce tutto ciò che vi ha trovato.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!(
        ".irp register, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19",
        "orr x3, x3, x\\register",
        ".endr",
        ".irp register, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30",
        "orr x3, x3, x\\register",
        ".endr",
        // Registri che il kernel usa entrando.
        "mrs x4, tpidr_el0",
        "orr x3, x3, x4",
        "mrs x4, tpidrro_el0",
        "orr x3, x3, x4",
        "bl {start}",
        "udf #0",
        start = sym start,
    )
}

pub(crate) fn hold_registers(value: u64) -> ! {
    // SAFETY: il kernel rifiuta il numero della chiamata, che non è mai valido, senza usare la memoria.
    // Il ciclo non finisce, quindi i registri modificati non servono più.
    unsafe {
        asm!(
            ".irp register, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15",
            "mov x\\register, x0",
            ".endr",
            ".irp register, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30",
            "mov x\\register, x0",
            ".endr",
            "2:",
            "mov x0, x8",
            "svc #0x80",
            "b 2b",
            in("x0") value,
            options(noreturn)
        )
    }
}

/// Il processore deve rifiutare ognuna di queste istruzioni. Dove x86-64 ha un'istruzione senza equivalente, la
/// prova tocca un altro comando riservato al kernel.
pub(crate) fn run_forbidden_instruction(behavior: Behavior) {
    // SAFETY: se il kernel non le ferma, le istruzioni cambiano solo i registri dichiarati o
    // l'esito della prova, che è comunque un errore.
    unsafe {
        match behavior {
            Behavior::Halt => halt(),
            Behavior::DisableInterrupts => asm!("msr daifset, #2"),
            // Il contatore con cui si misurano i tempi con precisione.
            Behavior::ReadPort => asm!("mrs {}, cntvct_el0", out(reg) _),
            Behavior::ReadControlRegister => asm!("mrs {}, ttbr0_el1", out(reg) _),
            // Descrizione delle cache.
            Behavior::ReadModelRegister => asm!("mrs {}, ctr_el0", out(reg) _),
            Behavior::FastCall => asm!("svc #0", inout("x0") 4_u64 => _, in("x8") 64_u64),
            Behavior::RaiseTimer => asm!("msr cntv_tval_el0, xzr"),
            // Una chiamata al firmware, da entrambi i livelli.
            Behavior::RaiseDoubleFault => asm!("hvc #0", clobber_abi("C")),
            Behavior::SingleStep => asm!("smc #0", clobber_abi("C")),
            Behavior::Breakpoint => asm!("brk #0"),
            Behavior::LeaveUserMemory => {
                asm!("br {}", in(reg) 0x8000_0000_0000_0000_u64);
            }
            // `ptrue p0.b`, di SVE, e `smstart`, di SME.
            Behavior::ExtendedRegisters => asm!(".inst 0x2518e3e0"),
            Behavior::WideRegisters => asm!(".inst 0xd503477f"),
            // ARM64 non segnala gli errori di calcolo.
            _ => {}
        }
    }
}

/// Esegue un'istruzione riservata al kernel.
pub(crate) fn halt() {
    // SAFETY: l'istruzione è vietata, quindi il processo termina qui.
    unsafe { asm!("wfi") };
}

pub(crate) fn execute(address: usize) {
    // SAFETY: l'indirizzo è valido oppure il kernel deve fermare il programma; se l'esecuzione fosse possibile, il
    // codice ritornerebbe subito.
    unsafe { asm!("blr {}", in(reg) address, clobber_abi("C")) };
}

/// Riempie i registri, chiama il kernel e si fa interrompere, poi li confronta.
pub(crate) fn check_registers() {
    for round in 0..200_u64 {
        let different: u64;
        // SAFETY: tutti i registri modificati sono dichiarati; x19 e x29 vengono ripristinati.
        unsafe {
            asm!(
                "stp x19, x29, [sp, #-32]!",
                "str x0, [sp, #16]",
                // Il registro 8 contiene il numero della chiamata, lo zero ne riceve il risultato.
                ".irp register, 1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15, 16",
                "add x\\register, x0, #\\register",
                ".endr",
                ".irp register, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30",
                "add x\\register, x0, #\\register",
                ".endr",
                "mov x8, #2",
                "svc #0x80",
                "mov w0, #0x8000",
                "2:",
                "subs w0, w0, #1",
                "b.ne 2b",
                // Ogni differenza resta in x8.
                "sub x8, x8, #2",
                "ldr x0, [sp, #16]",
                ".irp register, 1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15, 16",
                "sub x\\register, x\\register, x0",
                "sub x\\register, x\\register, #\\register",
                "orr x8, x8, x\\register",
                ".endr",
                ".irp register, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30",
                "sub x\\register, x\\register, x0",
                "sub x\\register, x\\register, #\\register",
                "orr x8, x8, x\\register",
                ".endr",
                "ldp x19, x29, [sp], #32",
                inout("x0") round.wrapping_mul(0x9e37_79b9_7f4a_7c15) => _,
                out("x8") different,
                out("x20") _, out("x21") _, out("x22") _, out("x23") _, out("x24") _,
                out("x25") _, out("x26") _, out("x27") _, out("x28") _,
                clobber_abi("C"),
            );
        }
        assert!(different == 0, "registri alterati");
    }
}

/// Primo dato indicato da [`nova_rt::thread::set_pointer`].
pub(crate) fn thread_value() -> usize {
    let value: usize;
    // SAFETY: legge il dato indicato da `set_pointer`.
    unsafe {
        asm!("mrs {0}, tpidr_el0", "ldr {0}, [{0}]", out(reg) value, options(nostack, readonly));
    }
    value
}

/// Chiama il kernel con lo stack in un punto qualsiasi, anche non allineato, e con tutti i flag accesi: non deve usare
/// il primo, e deve conservare i secondi.
pub(crate) fn change_flags() {
    const FLAGS: u64 = 0xf << 28;
    let text = "Flag alterati";
    for stack in [0, 1, 0x1_0008, u64::MAX, 0xffff_ffff_8000_0000] {
        for _ in 0..10 {
            let (result, flags, after, kernel): (u64, u64, u64, u64);
            // SAFETY: lo stack torna al suo posto prima della fine del blocco, che non lo usa.
            unsafe {
                asm!(
                    "mov {saved}, sp",
                    "mov sp, {stack}",
                    "msr nzcv, {flags}",
                    "svc #0x80",
                    "mrs {flags}, nzcv",
                    "mov {after}, sp",
                    "mov sp, {saved}",
                    "mrs {kernel}, tpidrro_el0",
                    saved = out(reg) _,
                    stack = in(reg) stack,
                    flags = inout(reg) FLAGS => flags,
                    after = out(reg) after,
                    kernel = out(reg) kernel,
                    in("x8") Call::Log as u64,
                    inout("x0") text.as_ptr().addr() as u64 => result,
                    in("x1") text.len(),
                );
            }
            assert!(result == 0, "messaggio rifiutato");
            assert!(flags == FLAGS && after == stack, "stato alterato");
            assert!(kernel == 0, "registro del kernel visibile");
        }
    }
}

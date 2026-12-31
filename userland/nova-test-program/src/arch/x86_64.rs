//! Prove con istruzioni di x86-64.

pub(crate) mod calls;
pub(crate) mod vectors;

use core::arch::{asm, naked_asm};

use nova_rt::Call;
use nova_rt::process::Outcome;

use crate::behavior::Behavior;
use crate::start;

/// Dove i programmi per Linux cercano le librerie.
pub(crate) const LIBRARIES: [&str; 2] = ["/lib64", "/lib/x86_64-linux-gnu"];
/// Fine di una libreria eseguita come un programma: dove dovrebbe cominciare non ci sono istruzioni.
pub(crate) const LIBRARY_OUTCOME: Outcome = Outcome::Exited(126);
/// Numero dell'architettura nei file ELF.
pub(crate) const MACHINE: u16 = 62;
/// Istruzioni che escono con il codice 9.
pub(crate) const EXIT_CODE: [u8; 11] = [0x31, 0xc0, 0xbf, 9, 0, 0, 0, 0xcd, 0x80, 0x0f, 0x0b];
/// Numeri degli errori, definiti dal processore: memoria vietata, da leggere o scrivere e da eseguire.
pub(crate) const MEMORY_ERROR: u8 = 14;
pub(crate) const EXECUTION_ERROR: u8 = 14;
/// Errore di [`halt`].
pub(crate) const HALT_ERROR: u8 = 13;
/// Errore dell'istruzione in [`calls::CODE`], se nessuno la riceve.
pub(crate) const CALL_ERROR: u8 = 6;

/// Il kernel passa tre argomenti e azzera gli altri registri. Il quarto argomento di `start`
/// riunisce tutto ciò che vi ha trovato.
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!(
        "or rcx, rax",
        "or rcx, rbx",
        "or rcx, rbp",
        "or rcx, r8",
        "or rcx, r9",
        "or rcx, r10",
        "or rcx, r11",
        "or rcx, r12",
        "or rcx, r13",
        "or rcx, r14",
        "or rcx, r15",
        "call {start}",
        "ud2",
        start = sym start,
    )
}

pub(crate) fn hold_registers(value: u64) -> ! {
    // SAFETY: il kernel rifiuta il numero della chiamata, che non è mai valido, senza usare la memoria.
    // Il ciclo non finisce, quindi i registri modificati non servono più.
    unsafe {
        asm!(
            "mov rbx, rdx",
            "2:",
            "mov rax, rdx",
            "int 0x80",
            "jmp 2b",
            in("rdx") value,
            in("rcx") value,
            options(noreturn)
        )
    }
}

/// Il processore deve rifiutare ognuna di queste istruzioni.
pub(crate) fn run_forbidden_instruction(behavior: Behavior) {
    // SAFETY: se il kernel non le ferma, le istruzioni cambiano solo i registri dichiarati o
    // l'esito della prova, che è comunque un errore.
    unsafe {
        match behavior {
            Behavior::Halt => asm!("hlt"),
            Behavior::DisableInterrupts => asm!("cli"),
            Behavior::ReadPort => asm!("in al, dx", in("dx") 0x3f8_u16, out("al") _),
            Behavior::ReadControlRegister => asm!("mov {}, cr3", out(reg) _),
            Behavior::ReadModelRegister => {
                asm!("rdmsr", in("ecx") 0xc000_0080_u32, out("eax") _, out("edx") _);
            }
            Behavior::FastCall => {
                asm!("syscall", inout("rax") 4_u64 => _, out("rcx") _, out("r11") _);
            }
            Behavior::RaiseTimer => asm!("int 0x40"),
            Behavior::RaiseDoubleFault => asm!("int 8"),
            Behavior::Breakpoint => asm!("int3"),
            Behavior::SingleStep => {
                asm!("pushfq", "or qword ptr [rsp], 0x100", "popfq", "nop", "nop");
            }
            Behavior::LeaveUserMemory => {
                asm!("jmp {}", in(reg) 0x8000_0000_0000_0000_u64);
            }
            // Uno diviso zero, con gli errori x87 attivi.
            Behavior::CalculationError => {
                let control = 0x0340_u16;
                asm!("fldcw [{}]", "fld1", "fldz", "fdivp", "fwait", in(reg) &raw const control);
            }
            Behavior::ExtendedRegisters => asm!("vpxorq zmm0, zmm0, zmm0"),
            Behavior::WideRegisters => asm!("vxorps ymm0, ymm0, ymm0"),
            _ => {}
        }
    }
}

/// Esegue un'istruzione riservata al kernel.
pub(crate) fn halt() {
    // SAFETY: l'istruzione è vietata, quindi il processo termina qui.
    unsafe { asm!("hlt") };
}

pub(crate) fn execute(address: usize) {
    // SAFETY: l'indirizzo è valido oppure il kernel deve fermare il programma; se l'esecuzione fosse possibile, il codice ritornerebbe subito.
    unsafe { asm!("call {}", in(reg) address, clobber_abi("C")) };
}

/// Riempie i registri, chiama il kernel e si fa interrompere, poi li confronta.
pub(crate) fn check_registers() {
    for round in 0..200_u64 {
        let different: u64;
        // SAFETY: tutti i registri modificati sono dichiarati; rbx e rbp vengono ripristinati.
        unsafe {
            asm!(
                "push rbx",
                "push rbp",
                "lea rbx, [rax + 1]",
                "lea rcx, [rax + 2]",
                "lea rdx, [rax + 3]",
                "lea rsi, [rax + 4]",
                "lea rdi, [rax + 5]",
                "lea rbp, [rax + 6]",
                "lea r8, [rax + 7]",
                "lea r9, [rax + 8]",
                "lea r10, [rax + 9]",
                "lea r11, [rax + 10]",
                "lea r12, [rax + 11]",
                "lea r13, [rax + 12]",
                "lea r14, [rax + 13]",
                "push rax",
                "mov eax, 2",
                "int 0x80",
                "mov eax, 100000",
                "2:",
                "dec eax",
                "jnz 2b",
                "pop rax",
                // Ogni differenza resta in r15.
                "xor r15d, r15d",
                "sub rbx, rax", "sub rbx, 1", "or r15, rbx",
                "sub rcx, rax", "sub rcx, 2", "or r15, rcx",
                "sub rdx, rax", "sub rdx, 3", "or r15, rdx",
                "sub rsi, rax", "sub rsi, 4", "or r15, rsi",
                "sub rdi, rax", "sub rdi, 5", "or r15, rdi",
                "sub rbp, rax", "sub rbp, 6", "or r15, rbp",
                "sub r8, rax", "sub r8, 7", "or r15, r8",
                "sub r9, rax", "sub r9, 8", "or r15, r9",
                "sub r10, rax", "sub r10, 9", "or r15, r10",
                "sub r11, rax", "sub r11, 10", "or r15, r11",
                "sub r12, rax", "sub r12, 11", "or r15, r12",
                "sub r13, rax", "sub r13, 12", "or r15, r13",
                "sub r14, rax", "sub r14, 13", "or r15, r14",
                "pop rbp",
                "pop rbx",
                inout("rax") round.wrapping_mul(0x9e37_79b9_7f4a_7c15) => _,
                out("rcx") _, out("rdx") _, out("rsi") _, out("rdi") _,
                out("r8") _, out("r9") _, out("r10") _, out("r11") _,
                out("r12") _, out("r13") _, out("r14") _,
                out("r15") different,
            );
        }
        assert!(different == 0, "registri alterati");
    }
}

/// Primo dato indicato da [`nova_rt::thread::set_pointer`].
pub(crate) fn thread_value() -> usize {
    let value: usize;
    // SAFETY: legge il dato indicato da `set_pointer`.
    unsafe { asm!("mov {}, fs:[0]", out(reg) value, options(nostack, readonly)) };
    value
}

/// Attiva i flag che potrebbero confondere il kernel: direzione delle copie, controllo
/// dell'allineamento, che sospende anche la protezione delle pagine utente, e attività annidata.
pub(crate) fn change_flags() {
    const FLAGS: u64 = 1 << 10 | 1 << 14 | 1 << 18;
    let text = "Flag alterati";
    for _ in 0..50 {
        let result: u64;
        // SAFETY: i flag tornano ai valori usati da Rust prima della fine del blocco.
        unsafe {
            asm!(
                "pushfq",
                "or qword ptr [rsp], {flags}",
                "popfq",
                "int 0x80",
                "push 0x202",
                "popfq",
                flags = const FLAGS,
                inout("rax") Call::Log as u64 => result,
                in("rdi") text.as_ptr(),
                in("rsi") text.len(),
            );
        }
        assert!(result == 0, "messaggio rifiutato");
    }
}

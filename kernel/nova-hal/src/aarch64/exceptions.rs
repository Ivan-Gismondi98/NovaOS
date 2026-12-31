//! Eccezioni e interrupt del processore.
//!
//! ARM64 ha una sola tabella con 16 ingressi: quattro tipi di evento per quattro provenienze. Ognuno salva i
//! registri sullo stack del kernel e chiama [`dispatch`].

use core::arch::{asm, global_asm};
use core::fmt;
use core::mem::{self, offset_of};
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

use super::defenses::{self, CALL_HYPERVISOR, CALL_SECURE_MONITOR, CLEAR_HISTORY, ENTRY_TABLES};
use super::processors::ProcessorTables;
use super::{firmware, interrupts, user};
use crate::Fault;

/// Registri salvati all'ingresso, nell'ordine usato dall'assembly.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Frame {
    general: [u64; 31],
    pub(super) stack: u64,
    /// Istruzione da cui riprendere.
    pub(super) instruction: u64,
    /// Stato del processore prima dell'eccezione.
    state: u64,
    /// Motivo dell'eccezione.
    syndrome: u64,
    /// Indirizzo dell'accesso fallito, quando il motivo ne ha uno.
    address: u64,
}

impl Frame {
    fn position(&self) -> user::Position {
        user::Position {
            instruction: self.instruction,
            stack: self.stack,
            flags: self.state,
        }
    }
}

const FRAME_SIZE: usize = size_of::<Frame>();
const _: () = assert!(FRAME_SIZE.is_multiple_of(16));

/// Aggiunto al numero dell'ingresso quando lo stack del kernel è esaurito.
const STACK_EXHAUSTED: u64 = 1 << 8;
/// Numero dell'ingresso di un interrupt arrivato durante il codice del kernel.
const INTERRUPT_IN_KERNEL: u64 = 5;
/// Numeri degli ingressi dai programmi a 64 bit: un errore o una chiamata, e un interrupt.
const ERROR_IN_PROGRAM: u64 = 8;
const INTERRUPT_IN_PROGRAM: u64 = 9;

// Un ingresso ha posto per 32 istruzioni. Prima di usare lo stack chiede al processore se vi si può scrivere: altrimenti
// il salvataggio dei registri causerebbe la stessa eccezione, all'infinito. `tpidrro_el0` e `tpidr_el0`, che il kernel
// non usa per sé, conservano due registri nel frattempo.
//
// Da un programma lo stack del kernel è invece vuoto, e basta sempre. Se le tabelle sono separate il codice della sezione
// `.entry` e la pagina di `ENTRY_TABLES` sono tutto ciò che del kernel esiste ancora: l'ingresso ripristina le tabelle
// prima di toccare altro, il ritorno le toglie per ultime.
global_asm!(
    ".macro nova_vector number",
    ".balign 0x80",
    "msr tpidrro_el0, x0",
    "sub x0, sp, #{size}",
    "at s1e1w, x0",
    "isb",
    "mrs x0, par_el1",
    "tbnz x0, #0, 1f",
    "mrs x0, tpidrro_el0",
    "sub sp, sp, #{size}",
    "stp x0, x1, [sp]",
    "add x1, sp, #{size}",
    "mov x0, #\\number",
    "b nova_enter_kernel",
    "1:",
    "msr tpidr_el0, x1",
    "mov x1, sp",
    "mrs x0, tpidr_el1",
    "ldr x0, [x0, #{emergency}]",
    "sub sp, x0, #{size}",
    "mrs x0, tpidrro_el0",
    "str x0, [sp]",
    "mrs x0, tpidr_el0",
    "str x0, [sp, #8]",
    "mov x0, #({exhausted} + \\number)",
    "b nova_enter_kernel",
    ".endm",
    ".macro nova_program_vector number",
    ".balign 0x80",
    "msr tpidrro_el0, x30",
    "adrp x30, {entry_tables}",
    "ldr x30, [x30, :lo12:{entry_tables}]",
    "cbz x30, 1f",
    "msr ttbr1_el1, x30",
    "isb",
    "1:",
    "mov x30, #\\number",
    "b nova_enter_from_program",
    ".endm",
    ".pushsection .entry.nova_vectors, \"ax\"",
    ".balign 0x800",
    ".globl nova_vectors",
    "nova_vectors:",
    ".irp number, 0, 1, 2, 3, 4, 5, 6, 7",
    "nova_vector \\number",
    ".endr",
    ".irp number, 8, 9, 10, 11, 12, 13, 14, 15",
    "nova_program_vector \\number",
    ".endr",
    ".balign 0x80",
    // In x30 il numero, il cui valore precedente è in `tpidrro_el0`.
    "nova_enter_from_program:",
    "sub sp, sp, #{size}",
    "stp x0, x1, [sp]",
    "stp x2, x3, [sp, #16]",
    "stp x4, x5, [sp, #32]",
    "stp x6, x7, [sp, #48]",
    "stp x8, x9, [sp, #64]",
    "stp x10, x11, [sp, #80]",
    "stp x12, x13, [sp, #96]",
    "stp x14, x15, [sp, #112]",
    "stp x16, x17, [sp, #128]",
    "stp x18, x19, [sp, #144]",
    "stp x20, x21, [sp, #160]",
    "stp x22, x23, [sp, #176]",
    "stp x24, x25, [sp, #192]",
    "stp x26, x27, [sp, #208]",
    "stp x28, x29, [sp, #224]",
    "mov x19, x30",
    "mrs x0, tpidrro_el0",
    "mrs x1, sp_el0",
    "stp x0, x1, [sp, #240]",
    "msr tpidrro_el0, xzr",
    "mrs x0, elr_el1",
    "mrs x1, spsr_el1",
    "stp x0, x1, [sp, #{instruction}]",
    "mrs x0, esr_el1",
    "mrs x1, far_el1",
    "stp x0, x1, [sp, #{syndrome}]",
    // Prima di qualunque salto indiretto: la cronologia dei salti del programma non deve guidare quelli del kernel.
    "mrs x4, tpidr_el1",
    "ldr x4, [x4, #{history}]",
    "cbz x4, 6f",
    "tbnz x4, #{clear}, 3f",
    "tbnz x4, #{hypervisor}, 4f",
    "tbnz x4, #{monitor}, 5f",
    "2:",
    "b . + 4",
    "subs x4, x4, #1",
    "b.ne 2b",
    "b 6f",
    "3:",
    // `clrbhb`.
    "hint #22",
    "b 6f",
    "4:",
    "movz w0, #{forget_low}",
    "movk w0, #{forget_high}, lsl #16",
    "hvc #0",
    "b 6f",
    "5:",
    "movz w0, #{forget_low}",
    "movk w0, #{forget_high}, lsl #16",
    "smc #0",
    "6:",
    // Nemmeno in anticipo si prosegue senza aver cancellato la cronologia.
    "dsb nsh",
    "isb",
    "mov x0, sp",
    "mov x1, x19",
    // I valori scelti dal programma non devono guidare letture anticipate.
    ".irp register, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19",
    "mov x\\register, xzr",
    ".endr",
    ".irp register, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30",
    "mov x\\register, xzr",
    ".endr",
    "bl {dispatch_program}",
    // Lo stack contiene i registri con cui il programma prosegue.
    ".globl nova_return_to_user",
    "nova_return_to_user:",
    "msr daifset, #0xf",
    "ldp x0, x1, [sp, #{instruction}]",
    "msr elr_el1, x0",
    "msr spsr_el1, x1",
    "ldp x0, x1, [sp, #240]",
    "msr tpidrro_el0, x0",
    "msr sp_el0, x1",
    "ldp x2, x3, [sp, #16]",
    "ldp x4, x5, [sp, #32]",
    "ldp x6, x7, [sp, #48]",
    "ldp x8, x9, [sp, #64]",
    "ldp x10, x11, [sp, #80]",
    "ldp x12, x13, [sp, #96]",
    "ldp x14, x15, [sp, #112]",
    "ldp x16, x17, [sp, #128]",
    "ldp x18, x19, [sp, #144]",
    "ldp x20, x21, [sp, #160]",
    "ldp x22, x23, [sp, #176]",
    "ldp x24, x25, [sp, #192]",
    "ldp x26, x27, [sp, #208]",
    "ldp x28, x29, [sp, #224]",
    "ldp x0, x1, [sp]",
    "add sp, sp, #{size}",
    "adrp x30, {entry_tables}",
    "add x30, x30, :lo12:{entry_tables}",
    "ldr x30, [x30, #8]",
    "cbz x30, 7f",
    "msr ttbr1_el1, x30",
    "isb",
    "7:",
    "mrs x30, tpidrro_el0",
    // Il programma lo può leggere.
    "msr tpidrro_el0, xzr",
    "eret",
    // Alcuni processori proseguono in anticipo oltre `eret`.
    "dsb nsh",
    "isb",
    ".popsection",
    ".pushsection .text.nova_enter_kernel, \"ax\"",
    // In x0 il numero, in x1 lo stack prima dell'eccezione. I due registri sono già salvati.
    "nova_enter_kernel:",
    "stp x2, x3, [sp, #16]",
    "stp x4, x5, [sp, #32]",
    "stp x6, x7, [sp, #48]",
    "stp x8, x9, [sp, #64]",
    "stp x10, x11, [sp, #80]",
    "stp x12, x13, [sp, #96]",
    "stp x14, x15, [sp, #112]",
    "stp x16, x17, [sp, #128]",
    "stp x18, x19, [sp, #144]",
    "stp x20, x21, [sp, #160]",
    "stp x22, x23, [sp, #176]",
    "stp x24, x25, [sp, #192]",
    "stp x26, x27, [sp, #208]",
    "stp x28, x29, [sp, #224]",
    "stp x30, x1, [sp, #240]",
    "mrs x2, elr_el1",
    "mrs x3, spsr_el1",
    "stp x2, x3, [sp, #{instruction}]",
    "mrs x2, esr_el1",
    "mrs x3, far_el1",
    "stp x2, x3, [sp, #{syndrome}]",
    // Un programma potrebbe leggere questo registro.
    "msr tpidrro_el0, xzr",
    "mov x1, x0",
    "mov x0, sp",
    "mov x29, xzr",
    "bl {dispatch}",
    "ldp x2, x3, [sp, #{instruction}]",
    "msr elr_el1, x2",
    "msr spsr_el1, x3",
    "ldp x2, x3, [sp, #16]",
    "ldp x4, x5, [sp, #32]",
    "ldp x6, x7, [sp, #48]",
    "ldp x8, x9, [sp, #64]",
    "ldp x10, x11, [sp, #80]",
    "ldp x12, x13, [sp, #96]",
    "ldp x14, x15, [sp, #112]",
    "ldp x16, x17, [sp, #128]",
    "ldp x18, x19, [sp, #144]",
    "ldp x20, x21, [sp, #160]",
    "ldp x22, x23, [sp, #176]",
    "ldp x24, x25, [sp, #192]",
    "ldp x26, x27, [sp, #208]",
    "ldp x28, x29, [sp, #224]",
    "ldr x30, [sp, #240]",
    "ldp x0, x1, [sp]",
    "add sp, sp, #{size}",
    "eret",
    ".popsection",
    size = const FRAME_SIZE,
    instruction = const offset_of!(Frame, instruction),
    syndrome = const offset_of!(Frame, syndrome),
    emergency = const offset_of!(ProcessorTables, emergency_top),
    exhausted = const STACK_EXHAUSTED,
    history = const offset_of!(ProcessorTables, history),
    clear = const CLEAR_HISTORY,
    hypervisor = const CALL_HYPERVISOR,
    monitor = const CALL_SECURE_MONITOR,
    forget_low = const firmware::FORGET_HISTORY & 0xffff,
    forget_high = const firmware::FORGET_HISTORY >> 16,
    entry_tables = sym ENTRY_TABLES,
    dispatch = sym dispatch,
    dispatch_program = sym dispatch_program,
);

unsafe extern "C" {
    static nova_vectors: u8;
    /// Torna a un programma con i registri che si trovano sullo stack, nella forma di [`Frame`].
    pub(super) fn nova_return_to_user();
}

/// Motivi dell'eccezione, i sei bit alti di `ESR_EL1`.
mod reason {
    pub(super) const UNKNOWN: u8 = 0x00;
    pub(super) const WAIT: u8 = 0x01;
    pub(super) const VECTOR_REGISTERS: u8 = 0x07;
    pub(super) const ILLEGAL_STATE: u8 = 0x0e;
    pub(super) const SYSTEM_CALL: u8 = 0x15;
    pub(super) const SYSTEM_REGISTER: u8 = 0x18;
    pub(super) const WIDE_VECTORS: u8 = 0x19;
    pub(super) const USER_INSTRUCTION: u8 = 0x20;
    pub(super) const INSTRUCTION: u8 = 0x21;
    pub(super) const INSTRUCTION_ALIGNMENT: u8 = 0x22;
    pub(super) const USER_DATA: u8 = 0x24;
    pub(super) const DATA: u8 = 0x25;
    pub(super) const STACK_ALIGNMENT: u8 = 0x26;
    pub(super) const CALCULATION: u8 = 0x2c;
    pub(super) const SYSTEM_ERROR: u8 = 0x2f;
    pub(super) const BREAKPOINT: u8 = 0x3c;
}

/// Eccezione da segnalare. Il testo comprende il motivo e i registri.
pub struct Exception {
    /// Numero dell'ingresso nella tabella, con [`STACK_EXHAUSTED`].
    entry: u64,
    frame: Frame,
}

impl Exception {
    #[must_use]
    pub fn is_breakpoint(&self) -> bool {
        self.is_synchronous() && self.vector() == reason::BREAKPOINT
    }

    /// Indica se l'errore viene da un programma e non dal kernel. Gli errori hardware restano del kernel in ogni caso.
    #[must_use]
    pub fn is_from_user(&self) -> bool {
        self.is_synchronous() && self.entry & 0xf >= 8
    }

    /// Motivo dell'eccezione, definito dal processore.
    #[must_use]
    pub fn vector(&self) -> u8 {
        (self.frame.syndrome >> 26 & 0x3f) as u8
    }

    /// Indirizzo che un programma ha usato in una pagina assente.
    #[must_use]
    pub fn missing_page(&self) -> Option<u64> {
        (self.is_from_user() && self.is_access() && self.is_missing()).then_some(self.frame.address)
    }

    /// Indirizzo che un programma ha cercato di modificare in una pagina presente.
    #[must_use]
    pub fn refused_write(&self) -> Option<u64> {
        const PERMISSION: u64 = 0b0011;
        let is_refused = self.is_from_user()
            && self.vector() == reason::USER_DATA
            && self.is_write()
            && self.status() >> 2 == PERMISSION;
        is_refused.then_some(self.frame.address)
    }

    /// Indirizzo dell'istruzione interrotta.
    #[must_use]
    pub fn instruction(&self) -> u64 {
        self.frame.instruction
    }

    fn is_synchronous(&self) -> bool {
        self.entry & 0b11 == 0
    }

    fn is_access(&self) -> bool {
        matches!(
            self.vector(),
            reason::USER_INSTRUCTION | reason::INSTRUCTION | reason::USER_DATA | reason::DATA
        )
    }

    fn is_write(&self) -> bool {
        self.frame.syndrome & 1 << 6 != 0
    }

    /// Esito di un accesso alla memoria: il tipo di errore e, negli ultimi due bit, il livello della tabella.
    fn status(&self) -> u64 {
        self.frame.syndrome & 0x3f
    }

    /// Traduzione assente.
    fn is_missing(&self) -> bool {
        self.status() >> 2 == 0b0001
    }
}

impl fmt::Display for Exception {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.entry & STACK_EXHAUSTED != 0 {
            formatter.write_str("stack del kernel esaurito: ")?;
        }
        formatter.write_str(match self.entry & 0b11 {
            1 => "interrupt inatteso",
            2 => "interrupt veloce inatteso",
            3 => "errore hardware (SError)",
            _ => match self.vector() {
                reason::UNKNOWN => "istruzione non valida",
                reason::WAIT => "istruzione di attesa vietata",
                reason::VECTOR_REGISTERS | reason::WIDE_VECTORS => "registri vettoriali vietati",
                reason::ILLEGAL_STATE => "stato di esecuzione non valido",
                reason::SYSTEM_CALL => "chiamata di sistema inattesa",
                reason::SYSTEM_REGISTER => "registro di sistema vietato",
                reason::USER_INSTRUCTION
                | reason::INSTRUCTION
                | reason::USER_DATA
                | reason::DATA => "errore di memoria",
                reason::INSTRUCTION_ALIGNMENT => "istruzione non allineata",
                reason::STACK_ALIGNMENT => "stack non allineato",
                reason::CALCULATION => "errore di calcolo",
                reason::SYSTEM_ERROR => "errore hardware",
                reason::BREAKPOINT => "punto di interruzione (BRK)",
                _ => "eccezione non prevista",
            },
        })?;
        let frame = &self.frame;
        if self.is_synchronous() && self.is_access() {
            let access = match self.vector() {
                reason::USER_INSTRUCTION | reason::INSTRUCTION => "esecuzione",
                _ if self.is_write() => "scrittura",
                _ => "lettura",
            };
            let status = match self.status() >> 2 {
                0b0000 => "indirizzo non rappresentabile",
                0b0001 => "pagina assente",
                0b0011 => "accesso vietato",
                0b1000 => "accesso non allineato",
                _ => "accesso non riuscito",
            };
            let address = frame.address;
            write!(formatter, ", {access} all'indirizzo {address:#x}, {status}")?;
        }
        write!(
            formatter,
            "\n  esr {:#010x}  elr {:#018x}  spsr {:#x}  sp {:#018x}",
            frame.syndrome, frame.instruction, frame.state, frame.stack
        )?;
        for (index, value) in frame.general.iter().enumerate() {
            let separator = if index % 4 == 0 { "\n  " } else { "  " };
            write!(formatter, "{separator}x{index:<2} {value:#018x}")?;
        }
        Ok(())
    }
}

static HANDLER: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());

/// # Safety
///
/// Va chiamata una sola volta, con gli interrupt disabilitati, un solo processore e i suoi dati già caricati.
pub(super) unsafe fn load(on_exception: fn(&Exception)) {
    HANDLER.store(on_exception as *mut (), Ordering::Relaxed);
    // SAFETY: garantito da chi chiama.
    unsafe { load_table() };
}

/// Collega la tabella al processore corrente.
///
/// # Safety
///
/// Va chiamata dopo [`load`] e dopo aver caricato i dati del processore corrente.
pub(super) unsafe fn load_table() {
    // SAFETY: la tabella è codice del kernel, allineata come richiede il processore.
    unsafe {
        asm!("msr vbar_el1, {}", "isb", in(reg) &raw const nova_vectors, options(nostack, preserves_flags));
    }
}

/// Chiamata da ogni ingresso, con gli interrupt disabilitati, sullo stack del codice interrotto o su quello di
/// emergenza.
extern "C" fn dispatch(frame: &mut Frame, entry: u64) {
    // Sullo stack di emergenza no: il gestore può passare a un altro thread, e la prossima eccezione lo sovrascriverebbe.
    if entry == INTERRUPT_IN_KERNEL && interrupts::dispatch() {
        return;
    }
    let exception = Exception {
        entry,
        frame: *frame,
    };
    report(&exception);
    if exception.is_breakpoint() {
        // Il processore indica l'istruzione stessa, che altrimenti si ripeterebbe.
        frame.instruction += 4;
    }
}

/// Chiamata da ogni ingresso da un programma, con gli interrupt disabilitati, sullo stack del kernel del suo thread.
extern "C" fn dispatch_program(frame: &mut Frame, entry: u64) {
    if entry == INTERRUPT_IN_PROGRAM && interrupts::dispatch() {
        if let Some(redirection) = user::before_return(Some(frame.position())) {
            frame.instruction = redirection.entry;
            frame.stack = redirection.stack;
        }
        return;
    }
    let exception = Exception {
        entry,
        frame: *frame,
    };
    if entry == ERROR_IN_PROGRAM {
        match exception.vector() {
            reason::SYSTEM_CALL if frame.syndrome as u16 == user::SYSTEM_CALL => {
                let [first, second, third, ..] = frame.general;
                frame.general[0] = user::system_call(frame.general[8], [first, second, third]);
                return;
            }
            reason::SYSTEM_CALL if frame.syndrome as u16 == user::FOREIGN_CALL => {
                if let Some(redirection) = user::redirection(frame.position()) {
                    frame.instruction = redirection.entry;
                    frame.stack = redirection.stack;
                    let _ = user::before_return(None);
                    return;
                }
            }
            reason::SYSTEM_CALL if frame.syndrome as u16 == user::RESUME => {
                if let Some(position) = user::resumption(frame.stack) {
                    frame.instruction = position.instruction;
                    frame.stack = position.stack;
                    frame.state = position.flags;
                    let _ = user::before_return(None);
                    return;
                }
            }
            // Con un salto a un indirizzo del kernel un programma può preparare le previsioni di altri.
            reason::USER_INSTRUCTION | reason::INSTRUCTION_ALIGNMENT
                if frame.address >> 63 != 0 =>
            {
                defenses::forget_predictions();
            }
            _ => {}
        }
    }
    report(&exception);
    let _ = user::before_return(None);
}

fn report(exception: &Exception) {
    let handler = HANDLER.load(Ordering::Relaxed);
    // SAFETY: `load` vi scrive soltanto una funzione di questo tipo, prima di attivare la tabella.
    let handler = unsafe { mem::transmute::<*mut (), fn(&Exception)>(handler) };
    handler(exception);
}

/// Provoca un errore del processore. Serve solo alle prove; ritorna soltanto dopo un punto di
/// interruzione.
///
/// # Panics
///
/// Con una divisione per zero, che ARM64 non segnala.
pub fn provoke(fault: Fault) {
    /// Indirizzo basso che il loader non mappa.
    const UNMAPPED: u64 = 0x1000;
    /// Né nella metà inferiore né in quella superiore: nessuna mappa può renderlo valido.
    const NOT_CANONICAL: u64 = 0x8000_0000_0000_0000;
    static DATA: [u32; 1] = [0xd65f_03c0];

    // SAFETY: ogni istruzione provoca l'eccezione prima di modificare la memoria. Il riempimento
    // dello stack ne sovrascrive il contenuto, ma non ritorna.
    unsafe {
        match fault {
            Fault::Breakpoint => asm!("brk #0", options(nomem, nostack)),
            Fault::DivideByZero => panic!("ARM64 non segnala la divisione per zero"),
            Fault::InvalidInstruction => asm!("udf #0", options(nomem, nostack)),
            Fault::InvalidAddress => {
                asm!("ldr {0}, [{0}]", inout(reg) NOT_CANONICAL => _, options(nostack));
            }
            Fault::UnmappedMemory => {
                asm!("ldr {0}, [{0}]", inout(reg) UNMAPPED => _, options(nostack));
            }
            Fault::WriteToCode => {
                asm!("strb wzr, [{}]", in(reg) &raw const nova_vectors, options(nostack));
            }
            Fault::ExecuteData => asm!("blr {}", in(reg) &raw const DATA, out("x30") _),
            Fault::ExecuteAt(address) => asm!("blr {}", in(reg) address, out("x30") _),
            Fault::StackOverflow => asm!("2:", "str xzr, [sp, #-16]!", "b 2b", options(noreturn)),
        }
    }
}

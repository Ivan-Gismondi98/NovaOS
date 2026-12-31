//! Ciò che della traduzione dipende da ARM64: registri, ingresso e ritorno, e ciò che una funzione che riceve un
//! segnale trova sullo stack.

use core::arch::{asm, naked_asm};
use core::mem::offset_of;

use nova_linux_abi::{Errno, Machine, SIGNAL_RETURN};
use nova_rt::{RESUME, placed};

use super::serve;
use super::signals::SignalCall;
use crate::load::Entry;
use crate::memory::Memory;

/// Byte sotto lo stack che un programma può usare senza spostarlo: qui nessuno.
pub(super) const RED_ZONE: u64 = 0;
/// Byte dell'istruzione `svc`.
pub(super) const CALL_LENGTH: u64 = 4;
/// Opzione di `open`: solo una cartella.
pub(crate) const DIRECTORY: u64 = 0o40_000;
/// Byte di un evento di `epoll`, e dove si trova il valore scelto dal programma, allineato.
pub(super) const EVENT: usize = 16;
pub(super) const EVENT_DATA: usize = 8;

/// Funzioni del processore da comunicare al programma: la virgola mobile e i registri vettoriali, che ogni processore
/// ha. Le altre il programma non le può chiedere al processore, e ne fa a meno.
pub(crate) fn capabilities() -> u64 {
    0b11
}

/// Un programma non può saperlo. Serve solo contro un difetto che riguarda x86-64.
pub(crate) fn is_emulated() -> bool {
    false
}

/// Indirizzo dei dati del thread del programma, che lo cambia senza chiamare nessuno.
pub(super) fn thread_data(_known: u64) -> u64 {
    let address;
    // SAFETY: leggere il registro non ha effetti.
    unsafe {
        asm!("mrs {}, tpidr_el0", out(reg) address, options(nomem, nostack, preserves_flags))
    };
    address
}

/// Registri del programma, nell'ordine in cui `receive` li salva.
#[derive(Clone, Copy, Default)]
#[repr(C, align(16))]
pub(super) struct Registers {
    /// Numero della chiamata, tra quelli di [`nova_linux_abi::number`], poi risultato. Non è un registro: il numero
    /// arriva in `x8`, e il risultato va in `x0` con [`Self::commit`].
    pub(super) value: u64,
    /// Da `x0` a `x5`.
    pub(super) arguments: [u64; 6],
    /// Da `x6` a `x30`.
    others: [u64; 25],
    pub(super) instruction: u64,
    pub(super) stack: u64,
    flags: u64,
}

const SIZE: usize = size_of::<Registers>();
/// Le tre parole da cui il kernel riprende il programma, vedere [`RESUME`].
const POSITION: usize = offset_of!(Registers, instruction);
const _: () = assert!(
    POSITION == 256 && offset_of!(Registers, stack) == 264 && offset_of!(Registers, flags) == 272
);

impl Registers {
    /// Parole di [`Self::to_words`].
    pub(super) const WORDS: usize = 34;

    /// Da `x0` allo stato del processore, nell'ordine in cui una funzione che riceve un segnale li può leggere e
    /// modificare.
    pub(super) fn to_words(self) -> [u64; Self::WORDS] {
        let mut words = [0; Self::WORDS];
        words[..6].copy_from_slice(&self.arguments);
        words[6..31].copy_from_slice(&self.others);
        words[31..].copy_from_slice(&[self.stack, self.instruction, self.flags]);
        words
    }

    pub(super) fn from_words(words: &[u64; Self::WORDS]) -> Self {
        let mut registers = Self {
            value: words[0],
            stack: words[31],
            instruction: words[32],
            flags: words[33],
            ..Self::default()
        };
        registers.arguments.copy_from_slice(&words[..6]);
        registers.others.copy_from_slice(&words[6..31]);
        registers
    }

    fn set(&mut self, register: usize, value: u64) {
        self.others[register - 6] = value;
    }

    /// Il numero della chiamata, come lo conosce questo processore.
    pub(super) fn own_number(&self) -> u64 {
        // `x8`.
        self.others[2] & 0xffff_ffff
    }

    /// Consegna `value` al programma come risultato.
    pub(super) fn commit(&mut self) {
        self.arguments[0] = self.value;
    }

    /// Argomenti di `clone`: opzioni, stack, i due indirizzi a cui scrivere e i dati del thread. Gli ultimi due arrivano
    /// nell'ordine opposto.
    pub(super) fn clone_arguments(&self) -> [u64; 5] {
        let [options, stack, parent, data, child, _] = self.arguments;
        [options, stack, parent, child, data]
    }

    /// Per l'inizio di un programma: il resto è azzerato, come su Linux.
    pub(super) fn new(entry: Entry) -> Self {
        Self {
            instruction: entry.address,
            stack: entry.stack,
            ..Self::default()
        }
    }

    /// Qui il ritorno non passa dallo stack del programma.
    ///
    /// # Safety
    ///
    /// Nessuna condizione: ne ha la versione per x86-64.
    pub(super) unsafe fn return_through_stack(&mut self) {}

    fn set_position(&mut self) {
        let position = placed::interrupted();
        self.instruction = position.instruction;
        self.stack = position.stack;
        self.flags = position.flags;
    }
}

/// Riporta nel processore i [`Registers`] in cima allo stack e riprende il programma. Lo fa il kernel: un salto
/// occuperebbe un registro.
macro_rules! restore_registers {
    () => {
        concat!(
            "ldp x0, x1, [sp, #8]\n",
            "ldp x2, x3, [sp, #24]\n",
            "ldp x4, x5, [sp, #40]\n",
            "ldp x6, x7, [sp, #56]\n",
            "ldp x8, x9, [sp, #72]\n",
            "ldp x10, x11, [sp, #88]\n",
            "ldp x12, x13, [sp, #104]\n",
            "ldp x14, x15, [sp, #120]\n",
            "ldp x16, x17, [sp, #136]\n",
            "ldp x18, x19, [sp, #152]\n",
            "ldp x20, x21, [sp, #168]\n",
            "ldp x22, x23, [sp, #184]\n",
            "ldp x24, x25, [sp, #200]\n",
            "ldp x26, x27, [sp, #216]\n",
            "ldp x28, x29, [sp, #232]\n",
            "ldr x30, [sp, #248]\n",
            "add sp, sp, #{position}\n",
            "svc #{resume}\n",
            "udf #0\n",
        )
    };
}

/// Salva sullo stack tutti i registri, chiama la funzione indicata e riprende come questa ha deciso.
macro_rules! answer_program {
    ($answer:path) => {
        naked_asm!(
            "sub sp, sp, #{size}",
            "stp x0, x1, [sp, #8]",
            "stp x2, x3, [sp, #24]",
            "stp x4, x5, [sp, #40]",
            "stp x6, x7, [sp, #56]",
            "stp x8, x9, [sp, #72]",
            "stp x10, x11, [sp, #88]",
            "stp x12, x13, [sp, #104]",
            "stp x14, x15, [sp, #120]",
            "stp x16, x17, [sp, #136]",
            "stp x18, x19, [sp, #152]",
            "stp x20, x21, [sp, #168]",
            "stp x22, x23, [sp, #184]",
            "stp x24, x25, [sp, #200]",
            "stp x26, x27, [sp, #216]",
            "stp x28, x29, [sp, #232]",
            "str x30, [sp, #248]",
            "mov x0, sp",
            "mov x29, xzr",
            "bl {answer}",
            restore_registers!(),
            size = const SIZE,
            position = const POSITION,
            resume = const RESUME,
            answer = sym $answer,
        )
    };
}

/// Riceve le istruzioni `svc #0`, vedere `nova_rt::placed::redirect_calls`. Tornano come prima tutti i registri tranne
/// `x0`, che anche Linux modifica. Questo programma non usa i registri vettoriali.
#[unsafe(naked)]
pub(super) unsafe extern "C" fn receive() {
    answer_program!(answer)
}

/// Riceve le interruzioni del programma, vedere `nova_rt::placed::interrupt_on`. Tutti i registri tornano come prima.
#[unsafe(naked)]
pub(super) unsafe extern "C" fn receive_interruption() {
    answer_program!(answer_interruption)
}

/// # Safety
///
/// Solo da `receive`, con registri validi tranne quelli che il kernel conserva.
unsafe extern "C" fn answer(registers: *mut Registers) {
    // SAFETY: garantito da chi chiama.
    unsafe {
        let own = &mut *registers;
        own.set_position();
        own.value = Machine::Arm64.common_number(own.own_number());
        serve(registers, false);
    }
}

/// # Safety
///
/// Come sopra, da `receive_interruption`.
unsafe extern "C" fn answer_interruption(registers: *mut Registers) {
    // SAFETY: garantito da chi chiama.
    unsafe {
        (*registers).set_position();
        serve(registers, true);
    }
}

/// Imposta tutti i registri come fa la fine di `receive`.
#[unsafe(naked)]
pub(super) unsafe extern "C" fn resume(registers: *const Registers) -> ! {
    naked_asm!(
        "mov sp, x0",
        restore_registers!(),
        position = const POSITION,
        resume = const RESUME,
    )
}

/// Parole di ciò che una funzione trova sullo stack: informazioni, contesto e, per chi ricostruisce le funzioni in
/// corso, l'inizio dell'elenco di quelle interrotte.
const CONTEXT: usize = 16;
const STACK: usize = CONTEXT + 2;
const MASK: usize = CONTEXT + 5;
/// Dopo l'indirizzo di un accesso vietato, che qui termina sempre il programma.
const REGISTERS: usize = CONTEXT + 23;
/// Descrizioni che Linux può ampliare, e che finiscono con una nulla. I programmi contano su tutto lo spazio.
const VECTORS: usize = CONTEXT + 58;
const PREVIOUS: usize = VECTORS + 512;
const FRAME: usize = PREVIOUS + 2;

/// Il contenuto dei registri vettoriali, come lo trova un programma su Linux: tipo e lunghezza, stato e controllo dei
/// calcoli, e i 32 registri.
#[repr(C, align(16))]
struct Vectors([u64; Self::WORDS]);

impl Vectors {
    const WORDS: usize = 66;
    const KIND: u64 = 0x4650_8001 | (8 * Self::WORDS as u64) << 32;

    fn save() -> Self {
        let mut vectors = Self([0; Self::WORDS]);
        let (status, control): (u64, u64);
        // SAFETY: scrive 512 byte dopo le prime due parole. I registri sono quelli del programma: questo non li usa.
        unsafe {
            asm!(
                ".arch_extension fp",
                ".arch_extension simd",
                "stp q0, q1, [{area}]",
                "stp q2, q3, [{area}, #32]",
                "stp q4, q5, [{area}, #64]",
                "stp q6, q7, [{area}, #96]",
                "stp q8, q9, [{area}, #128]",
                "stp q10, q11, [{area}, #160]",
                "stp q12, q13, [{area}, #192]",
                "stp q14, q15, [{area}, #224]",
                "stp q16, q17, [{area}, #256]",
                "stp q18, q19, [{area}, #288]",
                "stp q20, q21, [{area}, #320]",
                "stp q22, q23, [{area}, #352]",
                "stp q24, q25, [{area}, #384]",
                "stp q26, q27, [{area}, #416]",
                "stp q28, q29, [{area}, #448]",
                "stp q30, q31, [{area}, #480]",
                "mrs {status}, fpsr",
                "mrs {control}, fpcr",
                area = in(reg) &raw mut vectors.0[2],
                status = out(reg) status,
                control = out(reg) control,
                options(nostack, preserves_flags),
            );
        }
        vectors.0[0] = Self::KIND;
        vectors.0[1] = status & 0xffff_ffff | control << 32;
        vectors
    }

    /// Un programma può aver scritto qualunque valore: i bit riservati non hanno effetto.
    fn restore(&self) {
        let [status, control] = [self.0[1] & 0xffff_ffff, self.0[1] >> 32];
        // SAFETY: legge 512 byte dopo le prime due parole. I registri sono del programma.
        unsafe {
            asm!(
                ".arch_extension fp",
                ".arch_extension simd",
                "ldp q0, q1, [{area}]",
                "ldp q2, q3, [{area}, #32]",
                "ldp q4, q5, [{area}, #64]",
                "ldp q6, q7, [{area}, #96]",
                "ldp q8, q9, [{area}, #128]",
                "ldp q10, q11, [{area}, #160]",
                "ldp q12, q13, [{area}, #192]",
                "ldp q14, q15, [{area}, #224]",
                "ldp q16, q17, [{area}, #256]",
                "ldp q18, q19, [{area}, #288]",
                "ldp q20, q21, [{area}, #320]",
                "ldp q22, q23, [{area}, #352]",
                "ldp q24, q25, [{area}, #384]",
                "ldp q26, q27, [{area}, #416]",
                "ldp q28, q29, [{area}, #448]",
                "ldp q30, q31, [{area}, #480]",
                "msr fpsr, {status}",
                "msr fpcr, {control}",
                area = in(reg) &raw const self.0[2],
                status = in(reg) status,
                control = in(reg) control,
                options(nostack, readonly, preserves_flags),
            );
        }
    }
}

/// Modifica i registri come se il programma avesse chiamato la funzione, e lascia sul suo stack ciò che serve per
/// tornare.
pub(super) fn enter_signal(
    registers: &mut Registers,
    memory: &mut Memory,
    call: &SignalCall,
) -> Result<(), Errno> {
    let start = call.top.wrapping_sub(8 * FRAME as u64) & !15;
    let address = |word: usize| start + 8 * word as u64;
    let words = registers.to_words();
    let mut frame = [0; FRAME];
    frame[..CONTEXT].copy_from_slice(&call.information);
    frame[STACK..MASK].copy_from_slice(&call.stack);
    frame[MASK] = call.blocked;
    frame[REGISTERS..REGISTERS + Registers::WORDS].copy_from_slice(&words);
    frame[VECTORS..VECTORS + Vectors::WORDS].copy_from_slice(&Vectors::save().0);
    frame[PREVIOUS..].copy_from_slice(&words[29..31]);
    memory.write_words(start, &frame)?;

    let [information, context] = [0, CONTEXT].map(address);
    registers.arguments[..3].copy_from_slice(&[call.signal, information, context]);
    // Lo stesso del primo argomento, che è anche il posto del risultato.
    registers.value = call.signal;
    registers.set(29, address(PREVIOUS));
    let own = memory.clock().wrapping_add(SIGNAL_RETURN);
    registers.set(30, call.back.unwrap_or(own));
    registers.instruction = call.function;
    registers.stack = start;
    Ok(())
}

/// Riprende da dove il segnale aveva interrotto, con le modifiche della funzione. Restituisce i segnali che erano
/// bloccati.
pub(super) fn leave_signal(registers: &mut Registers, memory: &Memory) -> Result<u64, Errno> {
    let frame: [u64; FRAME] = memory.read_words(registers.stack)?;
    let vectors = frame[VECTORS..].first_chunk().ok_or(Errno::Fault)?;
    if vectors[0] == Vectors::KIND {
        Vectors(*vectors).restore();
    }
    // Dello stato del processore il kernel accetta solo i risultati dei confronti.
    let words = frame[REGISTERS..].first_chunk().ok_or(Errno::Fault)?;
    *registers = Registers::from_words(words);
    Ok(frame[MASK])
}

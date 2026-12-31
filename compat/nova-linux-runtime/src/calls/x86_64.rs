//! Ciò che della traduzione dipende da x86-64: registri, ingresso e ritorno, e ciò che una funzione che riceve un
//! segnale trova sullo stack.

use core::arch::x86_64::__cpuid;
use core::arch::{asm, naked_asm};
use core::ptr;

use nova_linux_abi::Errno;
use nova_rt::placed;

use super::serve;
use super::signals::SignalCall;
use crate::load::Entry;
use crate::memory::Memory;

/// Byte sotto lo stack che un programma può usare senza spostarlo.
pub(super) const RED_ZONE: u64 = 128;
/// Byte dell'istruzione `syscall`.
pub(super) const CALL_LENGTH: u64 = 2;
/// Opzione di `open`: solo una cartella.
pub(crate) const DIRECTORY: u64 = 0o200_000;
/// Byte di un evento di `epoll`, e dove si trova il valore scelto dal programma: qui non ci sono spazi tra i campi.
pub(super) const EVENT: usize = 12;
pub(super) const EVENT_DATA: usize = 4;

/// Funzioni del processore da comunicare al programma.
pub(crate) fn capabilities() -> u64 {
    __cpuid(1).edx.into()
}

/// Il processore è emulato da QEMU. La firma di chi esegue la macchina virtuale è «TCGTCGTCGTCG».
pub(crate) fn is_emulated() -> bool {
    __cpuid(1).ecx >> 31 == 1 && __cpuid(0x4000_0000).ebx == u32::from_le_bytes(*b"TCGT")
}

/// Indirizzo dei dati del thread del programma. `known` è l'ultimo stabilito con una chiamata, l'unico modo.
pub(super) fn thread_data(known: u64) -> u64 {
    known
}

/// Riportano nel processore i [`Registers`] in cima allo stack e riprendono il programma dopo una chiamata.
macro_rules! restore_registers {
    () => {
        concat!(
            restore_ordinary!(),
            // `rcx` e `r11`, che ogni chiamata modifica anche su Linux.
            "lea rsp, [rsp + 16]\n",
            "popfq\n",
            "pop rcx\n",
            "pop rsp\n",
            "jmp rcx\n",
        )
    };
}

/// Come sopra, da un punto qualsiasi del programma: tornano tutti i registri. `return_through_stack` ha già
/// preparato lo stack. `iretq` non lo userebbe, ma QEMU 8.2 non la accetta da un programma se è attiva SMAP.
macro_rules! restore_all_registers {
    () => {
        concat!(
            restore_ordinary!(),
            "pop rcx\n",
            "pop r11\n",
            "popfq\n",
            "lea rsp, [rsp + 8]\n",
            "pop rsp\n",
            "ret 128\n",
        )
    };
}

macro_rules! restore_ordinary {
    () => {
        concat!(
            "pop rax\n",
            "pop rdi\n",
            "pop rsi\n",
            "pop rdx\n",
            "pop r10\n",
            "pop r8\n",
            "pop r9\n",
            "pop rbx\n",
            "pop rbp\n",
            "pop r12\n",
            "pop r13\n",
            "pop r14\n",
            "pop r15\n",
        )
    };
}

/// Salva sullo stack i registri da `r15` a `rax`, chiama la funzione indicata e riprende come questa ha deciso.
macro_rules! answer_program {
    () => {
        concat!(
            "push r15\n",
            "push r14\n",
            "push r13\n",
            "push r12\n",
            "push rbp\n",
            "push rbx\n",
            "push r9\n",
            "push r8\n",
            "push r10\n",
            "push rdx\n",
            "push rsi\n",
            "push rdi\n",
            "push rax\n",
            "mov rdi, rsp\n",
            "call {answer}\n",
            "test al, al\n",
            "jnz 2f\n",
            restore_registers!(),
            "2:\n",
            restore_all_registers!(),
        )
    };
}

/// Registri del programma, nell'ordine in cui `receive` li salva.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(super) struct Registers {
    /// `rax`: numero della chiamata, poi risultato.
    pub(super) value: u64,
    pub(super) arguments: [u64; 6],
    /// `rbx`, `rbp` e da `r12` a `r15`.
    others: [u64; 6],
    /// `rcx` e `r11`: dopo una chiamata contengono istruzione e flag, come su Linux.
    temporaries: [u64; 2],
    flags: u64,
    pub(super) instruction: u64,
    pub(super) stack: u64,
}

impl Registers {
    /// Parole di [`Self::to_words`].
    pub(super) const WORDS: usize = 18;

    pub(super) fn to_words(self) -> [u64; Self::WORDS] {
        let mut words = [0; 18];
        words[0] = self.value;
        words[1..7].copy_from_slice(&self.arguments);
        words[7..13].copy_from_slice(&self.others);
        words[13..15].copy_from_slice(&self.temporaries);
        words[15..].copy_from_slice(&[self.flags, self.instruction, self.stack]);
        words
    }

    pub(super) fn from_words(words: &[u64; Self::WORDS]) -> Self {
        let mut registers = Self {
            value: words[0],
            temporaries: [words[13], words[14]],
            flags: words[15],
            instruction: words[16],
            stack: words[17],
            ..Self::default()
        };
        registers.arguments.copy_from_slice(&words[1..7]);
        registers.others.copy_from_slice(&words[7..13]);
        registers
    }

    /// Da `r8` a `rip`, nell'ordine in cui una funzione che riceve un segnale li può leggere e modificare.
    fn to_context(self) -> [u64; 17] {
        let [rdi, rsi, rdx, r10, r8, r9] = self.arguments;
        let [rbx, rbp, r12, r13, r14, r15] = self.others;
        let [rcx, r11] = self.temporaries;
        let rax = self.value;
        [
            r8,
            r9,
            r10,
            r11,
            r12,
            r13,
            r14,
            r15,
            rdi,
            rsi,
            rbp,
            rbx,
            rdx,
            rax,
            rcx,
            self.stack,
            self.instruction,
        ]
    }

    /// Tranne `flags`.
    fn from_context(words: &[u64; 17]) -> Self {
        let [
            r8,
            r9,
            r10,
            r11,
            r12,
            r13,
            r14,
            r15,
            rdi,
            rsi,
            rbp,
            rbx,
            rdx,
            rax,
            rcx,
            rsp,
            rip,
        ] = *words;
        Self {
            value: rax,
            arguments: [rdi, rsi, rdx, r10, r8, r9],
            others: [rbx, rbp, r12, r13, r14, r15],
            temporaries: [rcx, r11],
            instruction: rip,
            stack: rsp,
            ..Self::default()
        }
    }

    /// Prepara `restore_all_registers`, che salta all'indirizzo in cima allo stack. I byte più vicini possono essere
    /// in uso: i programmi li usano senza spostarlo.
    ///
    /// # Safety
    ///
    /// Lo stack deve essere quello di un programma in corso. Se non è scrivibile il processo termina.
    pub(super) unsafe fn return_through_stack(&mut self) {
        self.stack = self.stack.wrapping_sub(RED_ZONE + 8);
        let target = ptr::with_exposed_provenance_mut::<u64>(self.stack as usize);
        // SAFETY: garantito da chi chiama; più in basso non c'è nulla in uso.
        unsafe { target.write_unaligned(self.instruction) };
    }

    /// Il numero della chiamata, come lo conosce questo processore.
    pub(super) fn own_number(&self) -> u64 {
        self.value
    }

    /// Consegna `value` al programma come risultato: è già nel suo registro.
    pub(super) fn commit(&mut self) {}

    /// Argomenti di `clone`: opzioni, stack, i due indirizzi a cui scrivere e i dati del thread.
    pub(super) fn clone_arguments(&self) -> [u64; 5] {
        let [options, stack, parent, child, data, _] = self.arguments;
        [options, stack, parent, child, data]
    }

    /// Per l'inizio di un programma: il resto è azzerato, come su Linux.
    pub(super) fn new(entry: Entry) -> Self {
        /// Interrupt attivi, l'unica possibilità, e il bit sempre acceso.
        const FLAGS: u64 = 0x202;
        Self {
            instruction: entry.address,
            stack: entry.stack,
            flags: FLAGS,
            ..Self::default()
        }
    }
}

/// Riceve le istruzioni `syscall`, vedere `nova_rt::placed::redirect_calls`. Tornano come prima tutti i
/// registri tranne `rax`, `rcx` e `r11`, che anche Linux modifica. Questo programma non usa i registri
/// vettoriali.
#[unsafe(naked)]
pub(super) unsafe extern "C" fn receive() {
    naked_asm!(
        "push r11",
        "push rcx",
        "pushfq",
        "cld",
        "push [rsp]",
        "push rcx",
        answer_program!(),
        answer = sym answer,
    )
}

/// Riceve le interruzioni del programma, vedere `nova_rt::placed::interrupt_on`. Tutti i registri tornano
/// come prima.
#[unsafe(naked)]
pub(super) unsafe extern "C" fn receive_interruption() {
    naked_asm!(
        "sub rsp, 24",
        "push r11",
        "push rcx",
        answer_program!(),
        answer = sym answer_interruption,
    )
}

/// # Safety
///
/// Solo da `receive_interruption`, con registri validi tranne quelli che il kernel conserva.
unsafe extern "C" fn answer_interruption(registers: *mut Registers) -> bool {
    let position = placed::interrupted();
    // SAFETY: garantito da chi chiama.
    unsafe {
        (*registers).instruction = position.instruction;
        (*registers).stack = position.stack;
        (*registers).flags = position.flags;
        serve(registers, true)
    }
}

/// # Safety
///
/// Solo da `receive`, con registri validi.
unsafe extern "C" fn answer(registers: *mut Registers) -> bool {
    // SAFETY: garantito da chi chiama.
    unsafe { serve(registers, false) }
}

/// Imposta tutti i registri come fa la fine di `receive`.
#[unsafe(naked)]
pub(super) unsafe extern "C" fn resume(registers: *const Registers) -> ! {
    naked_asm!("mov rsp, rdi", restore_registers!())
}

/// Parole di ciò che una funzione trova sullo stack: indirizzo a cui tornare, contesto e informazioni.
const CONTEXT: usize = 1;
const REGISTERS: usize = CONTEXT + 5;
const VECTORS: usize = REGISTERS + 23;
const MASK: usize = CONTEXT + 37;
const INFORMATION: usize = CONTEXT + 38;
const FRAME: usize = INFORMATION + 16;

/// Il contenuto dei registri vettoriali, come lo trova un programma su Linux: nel formato del processore, con una
/// descrizione nella parte che questo non usa.
#[repr(C, align(64))]
struct Vectors([u8; Self::SIZE]);

impl Vectors {
    /// Registri x87 e SSE.
    const BASIC: usize = 512;
    /// Anche quelli AVX.
    const WIDE: usize = 832;
    const SIZE: usize = Self::WIDE + 4;
    /// Parti di cui NOVA OS permette l'uso.
    const COMPONENTS: u32 = 0b111;
    const DESCRIPTION: usize = 464;
    /// Segnano l'inizio della descrizione e la fine dei registri AVX.
    const START: u32 = 0x4650_5853;
    const END: u32 = 0x4650_5845;

    /// Il processore ha i registri AVX e il sistema ne permette l'uso.
    fn is_wide() -> bool {
        __cpuid(1).ecx & 1 << 27 != 0
    }

    /// Byte che contano.
    fn length() -> usize {
        if Self::is_wide() {
            Self::SIZE
        } else {
            Self::BASIC
        }
    }

    fn save() -> Self {
        let mut vectors = Self([0; Self::SIZE]);
        let area = &raw mut vectors.0;
        if !Self::is_wide() {
            // SAFETY: scrive 512 byte allineati. I registri sono quelli del programma: questo non li usa.
            unsafe { asm!("fxsave64 [{}]", in(reg) area, options(nostack, preserves_flags)) };
            return vectors;
        }
        // SAFETY: come sopra, per 832 byte.
        unsafe {
            asm!("xsave64 [{}]", in(reg) area, in("eax") Self::COMPONENTS, in("edx") 0, options(nostack, preserves_flags));
        }
        let description = [
            Self::START,
            Self::SIZE as u32,
            Self::COMPONENTS,
            0,
            Self::WIDE as u32,
        ];
        for (index, word) in description.into_iter().enumerate() {
            vectors.set_word(Self::DESCRIPTION + 4 * index, word);
        }
        vectors.set_word(Self::WIDE, Self::END);
        vectors
    }

    fn word(&self, offset: usize) -> u32 {
        let bytes = self.0[offset..].first_chunk().copied();
        u32::from_le_bytes(bytes.unwrap_or_default())
    }

    fn set_word(&mut self, offset: usize, value: u32) {
        self.0[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// Un programma può aver scritto qualunque valore.
    fn restore(mut self) {
        /// Prima metà di `MXCSR`: gli altri bit sono riservati, e il processore li rifiuta.
        const CONTROL: core::ops::Range<usize> = 26..28;
        self.0[CONTROL].fill(0);
        if !Self::is_wide() {
            // SAFETY: legge 512 byte allineati e senza bit riservati. I registri sono del programma.
            unsafe {
                asm!("fxrstor64 [{}]", in(reg) &raw const self.0, options(nostack, preserves_flags));
            }
            return;
        }
        let is_complete = self.word(Self::DESCRIPTION) == Self::START
            && self.word(Self::DESCRIPTION + 4) == Self::SIZE as u32
            && self.word(Self::WIDE) == Self::END;
        // Senza la descrizione valgono solo i primi 512 byte, e i registri AVX tornano a zero.
        let present = if is_complete {
            self.word(Self::BASIC) & Self::COMPONENTS
        } else {
            0b11
        };
        self.0[Self::BASIC..Self::BASIC + 64].fill(0);
        self.set_word(Self::BASIC, present);
        // SAFETY: legge 832 byte allineati, con una descrizione delle sole parti attive. Per il resto come sopra.
        unsafe {
            asm!("xrstor64 [{}]", in(reg) &raw const self.0, in("eax") Self::COMPONENTS, in("edx") 0, options(nostack, preserves_flags));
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
    /// Selettori di codice e stack, come li vede un programma su Linux.
    const SELECTORS: u64 = 0x33 | 0x2b << 48;
    /// Passo singolo e direzione delle copie.
    const CLEARED_FLAGS: u64 = 0x500;
    // Le librerie C lo indicano sempre.
    let back = call.back.ok_or(Errno::Fault)?;
    let length = Vectors::length();
    let vectors = call.top.wrapping_sub(length as u64) & !63;
    // Come dopo una `call`: l'indirizzo a cui tornare rompe l'allineamento a 16 byte.
    let start = (vectors.wrapping_sub(8 * FRAME as u64) & !15).wrapping_sub(8);

    let mut frame = [0; FRAME];
    frame[0] = back;
    frame[CONTEXT + 2..REGISTERS].copy_from_slice(&call.stack);
    frame[REGISTERS..REGISTERS + 17].copy_from_slice(&registers.to_context());
    frame[REGISTERS + 17] = registers.flags;
    frame[REGISTERS + 18] = SELECTORS;
    frame[VECTORS] = vectors;
    frame[MASK] = call.blocked;
    frame[INFORMATION..].copy_from_slice(&call.information);
    memory
        .write(vectors, length as u64)?
        .copy_from_slice(&Vectors::save().0[..length]);
    memory.write_words(start, &frame)?;

    let address = |word: usize| start + 8 * word as u64;
    registers.value = 0;
    registers.arguments[..3].copy_from_slice(&[
        call.signal,
        address(INFORMATION),
        address(CONTEXT),
    ]);
    registers.flags &= !CLEARED_FLAGS;
    registers.instruction = call.function;
    registers.stack = start;
    Ok(())
}

/// Riprende da dove il segnale aveva interrotto, con le modifiche della funzione. Restituisce i segnali che erano
/// bloccati.
pub(super) fn leave_signal(registers: &mut Registers, memory: &Memory) -> Result<u64, Errno> {
    /// Le sole che un programma può scegliere: risultati dei calcoli e direzione.
    const FLAGS: u64 = 0xcd5;
    const ALWAYS: u64 = 0x202;
    // La funzione ha già tolto l'indirizzo a cui tornare.
    let start = registers.stack.wrapping_sub(8);
    let frame: [u64; FRAME] = memory.read_words(start)?;
    let mut vectors = Vectors([0; Vectors::SIZE]);
    if frame[VECTORS] != 0 {
        let length = Vectors::length();
        vectors.0[..length].copy_from_slice(memory.read(frame[VECTORS], length as u64)?);
        vectors.restore();
    }
    let context = frame[REGISTERS..].first_chunk().ok_or(Errno::Fault)?;
    *registers = Registers::from_context(context);
    registers.flags = frame[REGISTERS + 17] & FLAGS | ALWAYS;
    Ok(frame[MASK])
}

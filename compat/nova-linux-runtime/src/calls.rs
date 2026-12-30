//! Chiamate del programma: arrivano qui dal kernel, che non le conosce, e diventano chiamate a NOVA OS.

mod confinement;
mod events;
mod network;
mod signals;
mod terminal;

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::arch::naked_asm;
use core::cell::Cell;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use core::time::Duration;

use nova_linux_abi::{
    Access, DIALOGS_PATH, Dialog, Errno, FileKind, FileRecord, PAGE, ProcessRecord, WakeRule,
    encode, memory_map, name, number, own_path, system_file,
};
use nova_linux_signals::SIGNALS;
use nova_program::files::{Bytes, Lock as FileLock, Scope};
use nova_rt::{log_format, placed, thread};

use crate::files::{self, ALL_BYTES, Files, INPUT, NEW_CONSOLE, OUTPUT, Saved, Source, flags};
use crate::load::{self, Entry, Refusal};
use crate::memory::{ANONYMOUS, Memory, READ_WRITE, SHARING};
use crate::processes::{Check, Content, Isolation, Processes, Status};
use crate::shared::{self, MemoryFile};
use crate::sound::pcm::{self, Pcm};
use crate::threads::{
    Event, Futexes, Lock, Pause, Progress, ThreadSignals, ThreadState, announce_join, is_past,
};
use confinement::{Guard, ISOLATION, OWN_NETWORK};
use signals::{KILL, PIPE, Signals};

/// Utente e gruppo comunicati al programma. Non corrispondono a nulla in NOVA OS.
pub(crate) const USER: u64 = 1000;

/// Richieste di `clone`.
const SET_DATA: u64 = 0x8_0000;
const TELL_PARENT: u64 = 0x10_0000;
const CLEAR_AT_END: u64 = 0x20_0000;
const TELL_CHILD: u64 = 0x100_0000;
/// Di `arch_prctl`.
const SET_FS: u64 = 0x1002;
/// Radice e cartella corrente in comune.
const SHARES_ROOT: u64 = 0x200;
/// Byte sotto lo stack che un programma può usare senza spostarlo.
const RED_ZONE: u64 = 128;
/// Con `preadv2` e `pwritev2` indica la posizione attuale del file.
const NO_POSITION: u64 = u64::MAX;
const NANOSECONDS: u64 = 1_000_000_000;
/// Segnale per un accesso vietato.
const BAD_ACCESS: u8 = 11;
/// Il più lungo elenco di parti di `readv` e `writev`.
const MAX_PARTS: u64 = 1024;
/// Più di quelle di Linux. Le chiamate successive contano come una sola.
const NUMBERS: usize = 512;

/// Cartella corrente, al posto di un descrittore.
const HERE: u64 = -100_i64 as u64;
/// Il collegamento stesso, non la sua destinazione.
const NO_FOLLOW: u64 = 0x100;

/// Pagine dello stack con cui NOVA OS avvia un thread: serve solo a tradurne le chiamate.
const CALL_STACK_PAGES: u32 = 16;

/// Stato di tutto il processo, impostato una volta, prima che il programma inizi. Si usa solo con [`LOCK`].
static LINUX: AtomicPtr<Linux> = AtomicPtr::new(ptr::null_mut());
static LOCK: Lock = Lock::new();

/// Stato del programma.
pub(crate) struct Linux {
    memory: Memory,
    files: Files,
    signals: Signals,
    /// Quello che esegue la chiamata in corso.
    thread: ThreadState,
    /// Thread del programma.
    threads: u64,
    futexes: Futexes,
    /// La chiamata deve attendere e poi ripetersi.
    pause: Option<Pause>,
    /// Chiamate non supportate già segnalate nel registro.
    reported: [bool; NUMBERS + 1],
    processes: Processes,
    /// Processo sospeso da `vfork`, mentre il suo thread fa la parte di quello nuovo.
    original: Option<Box<Original>>,
    /// Un segnale ha sospeso il processo: nessun thread prosegue.
    is_stopped: bool,
    /// Il processo deve finire così appena la chiamata termina.
    ending: Option<Status>,
    /// Ciò a cui il processo ha rinunciato.
    guard: Guard,
}

/// Stato da ripristinare quando il nuovo processo esegue un programma o finisce.
struct Original {
    /// Numero del thread che ne ha preso il posto. Gli altri attendono.
    thread: u64,
    registers: Registers,
    files: Saved,
    actions: [[u64; 4]; SIGNALS],
    blocked: u64,
    /// Segnali in attesa per il processo e per il thread.
    pending: [u64; 2],
    /// Numeri dell'originale e di chi lo ha avviato.
    number: u64,
    number_of_thread: u64,
    parent: u64,
    /// Dati del thread, che il nuovo processo può avere propri.
    data: u64,
    /// Il nuovo processo ha la stessa radice, e l'ha tolta a entrambi.
    shares_root: bool,
    loses_files: bool,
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
struct Registers {
    /// `rax`: numero della chiamata, poi risultato.
    value: u64,
    arguments: [u64; 6],
    /// `rbx`, `rbp` e da `r12` a `r15`.
    others: [u64; 6],
    /// `rcx` e `r11`: dopo una chiamata contengono istruzione e flag, come su Linux.
    temporaries: [u64; 2],
    flags: u64,
    instruction: u64,
    stack: u64,
}

impl Registers {
    fn to_words(self) -> [u64; 18] {
        let mut words = [0; 18];
        words[0] = self.value;
        words[1..7].copy_from_slice(&self.arguments);
        words[7..13].copy_from_slice(&self.others);
        words[13..15].copy_from_slice(&self.temporaries);
        words[15..].copy_from_slice(&[self.flags, self.instruction, self.stack]);
        words
    }

    fn from_words(words: &[u64; 18]) -> Self {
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
    unsafe fn return_through_stack(&mut self) {
        self.stack = self.stack.wrapping_sub(RED_ZONE + 8);
        let target = ptr::with_exposed_provenance_mut::<u64>(self.stack as usize);
        // SAFETY: garantito da chi chiama; più in basso non c'è nulla in uso.
        unsafe { target.write_unaligned(self.instruction) };
    }

    /// Per l'inizio di un programma: il resto è azzerato, come su Linux.
    fn new(entry: Entry) -> Self {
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
unsafe extern "C" fn receive() {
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
unsafe extern "C" fn receive_interruption() {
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

/// Thread del programma. Si trova alla fine dello stack su cui arrivano le sue chiamate, quindi subito dopo i
/// registri salvati da `receive`.
#[repr(align(16))]
struct Thread(ThreadState);

/// # Safety
///
/// Solo da `receive`, con registri validi.
unsafe extern "C" fn answer(registers: *mut Registers) -> bool {
    // SAFETY: garantito da chi chiama.
    unsafe { serve(registers, false) }
}

/// `is_answered` indica che il programma non ha chiamato il sistema: può solo ricevere segnali. Vero se il programma
/// riprende da un punto qualsiasi, con `restore_all_registers`.
///
/// # Safety
///
/// `registers` deve essere in cima allo stack preparato da `run_thread`.
unsafe fn serve(registers: *mut Registers, mut is_answered: bool) -> bool {
    // SAFETY: lo stack indicato da `run_thread` finisce dove inizia il valore `Thread`.
    let thread = unsafe { &mut *registers.add(1).cast::<Thread>() };
    // SAFETY: garantito da chi chiama.
    let registers = unsafe { &mut *registers };
    thread.0.progress = Progress::default();
    thread.0.is_exact = is_answered;
    let mut previous = None;
    loop {
        LOCK.lock();
        // I riferimenti ai file si contano solo con il blocco.
        drop(previous.take());
        // SAFETY: `run` ha impostato l'indirizzo e il blocco esclude gli altri thread.
        let linux = unsafe { &mut *LINUX.load(Ordering::Relaxed) };
        let next = linux.serve(registers, &mut thread.0, is_answered);
        LOCK.unlock();
        is_answered |= matches!(next, Next::Rest(_));
        match next {
            Next::Resume => {
                if thread.0.is_exact {
                    // SAFETY: il programma era in corso, oppure `rt_sigreturn` ne ha letto lo stack.
                    unsafe { registers.return_through_stack() };
                }
                return thread.0.is_exact;
            }
            Next::Wait(pause) | Next::Rest(pause) => {
                pause.wait();
                previous = Some(pause);
            }
            // SAFETY: nessuno ha riferimenti a questo stack.
            Next::Leave => unsafe { thread::exit() },
        }
    }
}

enum Next {
    /// Il programma prosegue con i registri attuali.
    Resume,
    /// La chiamata va ripetuta dopo la pausa.
    Wait(Pause),
    /// La chiamata è finita, ma il processo è sospeso.
    Rest(Pause),
    /// Il thread è finito.
    Leave,
}

/// Primo ingresso di un thread nel programma.
///
/// # Safety
///
/// I registri devono indicare codice e stack del programma. Da qui il thread esegue solo il programma e
/// `receive`: le funzioni in corso non riprendono.
unsafe fn run_thread(state: ThreadState, registers: &Registers) -> ! {
    if state.data != 0 {
        let data = ptr::with_exposed_provenance_mut(state.data as usize);
        // SAFETY: `fs` appartiene al programma, che ha scelto l'indirizzo. Uno errato resta zero.
        let _ = unsafe { thread::set_pointer(data) };
    }
    let thread = Thread(state);
    let stack = (&raw const thread).addr();
    // SAFETY: `receive` rispetta le regole della chiamata. Usa lo stack sotto `thread`, dove restano solo
    // valori che nessuno leggerà più dopo `resume`.
    let result = unsafe { placed::redirect_calls(receive as *const () as usize, stack) };
    if let Err(error) = result {
        panic!("chiamate del programma non ricevute: {error:?}");
    }
    // SAFETY: garantito da chi chiama.
    unsafe { resume(registers) }
}

/// Imposta tutti i registri come fa la fine di `receive`.
#[unsafe(naked)]
unsafe extern "C" fn resume(registers: *const Registers) -> ! {
    naked_asm!("mov rsp, rdi", restore_registers!())
}

/// Dati di un nuovo thread.
struct Beginning {
    state: ThreadState,
    registers: Registers,
}

extern "C" fn begin_thread(beginning: usize) -> ! {
    let beginning = ptr::with_exposed_provenance_mut::<Beginning>(beginning);
    // SAFETY: `create_thread` ha consegnato qui il valore, che nessun altro usa.
    let beginning = *unsafe { Box::from_raw(beginning) };
    // SAFETY: i registri sono quelli del thread che lo ha creato, con lo stack indicato per questo.
    unsafe { run_thread(beginning.state, &beginning.registers) }
}

pub(crate) fn seconds_and_nanoseconds(time: Duration) -> [u64; 2] {
    [time.as_secs(), u64::from(time.subsec_nanos())]
}

fn duration([seconds, nanoseconds]: [u64; 2]) -> Result<Duration, Errno> {
    if seconds > i64::MAX as u64 || nanoseconds >= NANOSECONDS {
        return Err(Errno::Invalid);
    }
    Ok(Duration::new(seconds, nanoseconds as u32))
}

/// Ora dell'orologio indicato.
pub(crate) fn clock(id: u64) -> Result<Duration, Errno> {
    match id {
        // Data, anche nella versione meno precisa.
        0 | 5 => nova_rt::date().ok_or(Errno::Invalid),
        // Tempo dall'avvio, nelle varianti di Linux.
        1 | 4 | 6 | 7 => Ok(nova_rt::now()),
        // Tempo di processore di questo processo. Quello di un solo thread non si conosce: vale lo stesso, che non è
        // mai di meno e non torna mai indietro.
        2 | 3 => {
            let usage = nova_rt::process::own_usage().map_err(|_| Errno::Io)?;
            Ok(Duration::from_nanos(usage.processor))
        }
        _ => Err(Errno::Invalid),
    }
}

/// Di `mmap`: solo per questo processo, e codice da eseguire.
const PRIVATE: u64 = 2;
const EXECUTE: u64 = 4;

impl Linux {
    pub(crate) fn new(memory: Memory, files: Files, processes: Processes) -> Self {
        Self {
            memory,
            files,
            signals: Signals::new(),
            thread: ThreadState::default(),
            threads: 1,
            futexes: Futexes::default(),
            pause: None,
            reported: [false; NUMBERS + 1],
            processes,
            original: None,
            is_stopped: false,
            ending: None,
            guard: Guard::default(),
        }
    }

    /// Passa l'esecuzione al programma.
    pub(crate) fn run(mut self, entry: Entry) -> ! {
        let [ignored, blocked] = self.processes.sets;
        self.signals.ignore(ignored);
        let state = self.new_thread(self.processes.number, blocked);
        self.publish();
        LINUX.store(Box::into_raw(Box::new(self)), Ordering::Relaxed);
        // SAFETY: `load` ha preparato il programma e il suo stack.
        unsafe { run_thread(state, &Registers::new(entry)) }
    }

    /// Esegue la chiamata di `thread`. Se è già finita, riprende il programma quando non è più sospeso.
    fn serve(
        &mut self,
        registers: &mut Registers,
        thread: &mut ThreadState,
        is_answered: bool,
    ) -> Next {
        if let Some(original) = &self.original
            && original.thread != thread.number
        {
            return Next::Wait(Pause::join());
        }
        core::mem::swap(&mut self.thread, thread);
        let next = if is_answered || self.is_stopped {
            self.rest(registers, is_answered)
        } else {
            self.perform(registers)
        };
        core::mem::swap(&mut self.thread, thread);
        if matches!(next, Next::Leave) {
            // Lo stack che lo contiene sparisce senza liberarlo.
            drop(core::mem::take(thread));
        }
        next
    }

    fn new_thread(&mut self, number: u64, blocked: u64) -> ThreadState {
        let signals = ThreadSignals::new(number, blocked);
        self.signals.threads.push(Rc::clone(&signals));
        ThreadState {
            number,
            signals,
            ..ThreadState::default()
        }
    }

    /// Modifica i registri con cui il programma riprende.
    fn perform(&mut self, registers: &mut Registers) -> Next {
        let call = registers.value;
        match call {
            _ if self.is_filtered(registers) => {}
            number::CLONE => {
                /// La memoria resta in comune e l'originale attende: l'unico caso realizzabile così.
                const SHARED_AND_WAITING: u64 = 0x4100;
                /// Segnale alla fine, che qui non arriva comunque.
                const SIGNAL: u64 = 0xff;
                /// Memoria, file, segnali e numero di processo in comune, con dati propri: un thread.
                const THREAD: u64 = 0x9_0d00;
                /// Un processo separato, con eventuali dati propri.
                const FORK: u64 = SET_DATA | TELL_PARENT | CLEAR_AT_END | TELL_CHILD | ISOLATION;
                let [options, stack, ..] = registers.arguments;
                if options & !(SIGNAL | SET_DATA | SHARES_ROOT) == SHARED_AND_WAITING {
                    self.split(registers, stack);
                } else if options & THREAD == THREAD {
                    registers.value = encode(self.create_thread(registers));
                } else if options & !(SIGNAL | FORK) == 0 {
                    registers.value = encode(self.fork(registers, registers.arguments));
                } else {
                    registers.value = encode(Err(self.refuse(number::CLONE)));
                }
            }
            number::VFORK => self.split(registers, 0),
            number::FORK => registers.value = encode(self.fork(registers, [0; 6])),
            number::EXECVE => {
                if let Err(error) = self.execute(registers) {
                    registers.value = encode(Err(error));
                }
            }
            number::EXIT if self.threads > 1 && self.original.is_none() => {
                self.leave();
                return Next::Leave;
            }
            number::RT_SIGRETURN => {
                if self.leave_signal(registers).is_err() {
                    self.ending = Some(Status::Signal(BAD_ACCESS));
                }
                self.thread.is_exact = true;
            }
            number::SIGALTSTACK => registers.value = encode(self.set_stack(registers)),
            call => {
                let waits_apart = self.waits_apart(call, registers.arguments);
                if waits_apart {
                    core::mem::swap(&mut *self.files.turn.borrow_mut(), &mut self.thread.turn);
                    self.files.turn.borrow_mut().begin();
                }
                let result = self.answer(call, registers.arguments);
                if waits_apart {
                    core::mem::swap(&mut *self.files.turn.borrow_mut(), &mut self.thread.turn);
                    if let Some(expected) = self.thread.turn.end() {
                        // I registri sono ancora quelli della chiamata, che va ripetuta.
                        return Next::Wait(Pause::new(Event::Disk(expected), None));
                    }
                }
                registers.value = encode(result);
            }
        }
        if let Some(status) = self.ending.take() {
            self.end(status, registers);
        }
        let mut pause = self.pause.take();
        if pause.is_some() {
            registers.value = call;
        } else {
            self.restore_blocked();
        }
        // Il nuovo processo di `vfork` non riceve quelli dell'originale.
        if self.original.is_none() {
            self.collect();
            if self.ending.is_none() {
                self.deliver(registers, &mut pause);
            }
            if let Some(status) = self.ending.take() {
                self.end(status, registers);
            }
        }
        // Una chiamata che attende ancora non ha cambiato nulla: avvisare gli altri potrebbe non finire mai.
        let mut moved = self.files.moved.take();
        let used = self.files.used.take();
        if pause.is_none() {
            moved.extend(used);
        }
        let changes = if self.files.changed.take() {
            None
        } else {
            Some(&moved[..])
        };
        if self.threads > 1 && changes.is_none_or(|files| !files.is_empty()) {
            self.futexes.notify_files(&self.signals.threads, changes);
        }
        let watched = pause
            .as_mut()
            .map(|pause| core::mem::take(&mut pause.files));
        *self.thread.signals.watched.borrow_mut() = watched.unwrap_or_default();
        self.arm();
        match pause {
            Some(pause) => Next::Wait(self.listen(pause)),
            None if self.is_stopped => self.rest(registers, true),
            None => Next::Resume,
        }
    }

    /// La chiamata può attendere il servizio dei file senza fermare gli altri thread, vedere [`crate::disk`]: ripeterla
    /// dall'inizio dà lo stesso risultato. Con un thread solo non serve.
    fn waits_apart(&self, call: u64, arguments: [u64; 6]) -> bool {
        const LOCKS: [u64; 6] = [5, 6, 7, 36, 37, 38];
        // Una chiamata già cominciata finisce nello stesso modo, anche se intanto gli altri thread sono finiti.
        if self.thread.turn.has_begun() {
            return true;
        }
        if self.threads == 1 || self.original.is_some() {
            return false;
        }
        match call {
            number::OPEN
            | number::OPENAT
            | number::CREAT
            | number::STAT
            | number::LSTAT
            | number::NEWFSTATAT
            | number::STATX
            | number::ACCESS
            | number::FACCESSAT
            | number::FACCESSAT2
            | number::MKDIR
            | number::MKDIRAT
            | number::RMDIR
            | number::UNLINK
            | number::UNLINKAT
            | number::RENAME
            | number::RENAMEAT
            | number::RENAMEAT2 => return true,
            number::FCNTL if !LOCKS.contains(&arguments[1]) => return false,
            number::READ
            | number::WRITE
            | number::READV
            | number::WRITEV
            | number::PREAD64
            | number::PWRITE64
            | number::PREADV
            | number::PREADV2
            | number::PWRITEV
            | number::PWRITEV2
            | number::CLOSE
            | number::FSTAT
            | number::FSYNC
            | number::FDATASYNC
            | number::FTRUNCATE
            | number::GETDENTS64
            | number::FCNTL
            | number::FLOCK => {}
            _ => return false,
        }
        self.files
            .get(arguments[0])
            .is_ok_and(|open| matches!(open.source, Source::File { .. } | Source::Directory { .. }))
    }

    /// Il processo è sospeso, o lo era: attende un segnale che lo riprenda.
    fn rest(&mut self, registers: &mut Registers, is_answered: bool) -> Next {
        if is_answered && self.original.is_some() {
            // Il nuovo processo di `vfork` non riceve i segnali dell'originale, che li trova alla chiamata successiva.
            return Next::Resume;
        }
        self.collect();
        if is_answered && !self.is_stopped && self.ending.is_none() {
            self.deliver(registers, &mut None);
        }
        if let Some(status) = self.ending.take() {
            self.end(status, registers);
        }
        if !self.is_stopped && is_answered {
            self.arm();
            return Next::Resume;
        }
        if !self.is_stopped {
            return self.perform(registers);
        }
        let pause = self.listen(Pause::new(Event::Nothing, None));
        if is_answered {
            Next::Rest(pause)
        } else {
            Next::Wait(pause)
        }
    }

    /// Crea un processo con una copia di memoria e file. Prosegue solo il thread che lo ha chiesto.
    /// Gli argomenti sono quelli di `clone`.
    fn fork(&mut self, registers: &Registers, arguments: [u64; 6]) -> Result<u64, Errno> {
        if self.original.is_some() {
            return Err(self.refuse(number::FORK));
        }
        let [options, stack, parent, child, data, _] = arguments;
        let has = |option| options & option != 0;
        let guard = self.guard.for_child(options)?;
        let isolation = Isolation {
            is_isolated: guard.is_isolated,
            has_network: !has(OWN_NETWORK),
        };
        self.files.sends_content |= guard.is_isolated;
        let number = self.processes.reserve(guard.is_isolated)?;
        if has(TELL_PARENT) {
            let target = self.memory.write(parent, 4)?;
            target.copy_from_slice(&(number as u32).to_le_bytes());
        }
        let mut copy = *registers;
        copy.value = 0;
        if stack != 0 {
            copy.stack = stack;
        }
        let mut words = vec![
            self.thread.signals.blocked.get(),
            if has(CLEAR_AT_END) { child } else { 0 },
            if has(TELL_CHILD) { child } else { 0 },
            if has(SET_DATA) {
                data
            } else {
                self.thread.data
            },
        ];
        words.extend(self.thread.stack);
        words.extend(copy.to_words());
        words.extend(self.signals.actions.as_flattened());
        words.extend(guard.to_words());
        words.extend(self.memory.to_words());
        let words = shared::windows().into_iter().chain(words);
        let state: Vec<u8> = words.flat_map(u64::to_le_bytes).collect();
        let program = self.files.program().to_vec();
        let content = Content::Copy(&state);
        self.processes.start(
            number,
            &program,
            content,
            &mut self.files,
            [0; 2],
            isolation,
        )?;
        Ok(number)
    }

    /// Prosegue il programma di cui questo processo ha una copia, creata da [`Self::fork`].
    pub(crate) fn resume(words: &[u64], files: Files, processes: Processes) -> ! {
        let parts = words.split_first_chunk().and_then(|(thread, rest)| {
            let (registers, rest) = rest.split_first_chunk()?;
            let (actions, rest) = rest.split_at_checked(4 * SIGNALS)?;
            let (guard, memory) = Guard::from_words(rest)?;
            let memory = Memory::from_words(memory)?;
            Some((thread, registers, actions, (memory, guard)))
        });
        let Some((&[blocked, clear, tell, data, start, options, size], registers, actions, rest)) =
            parts
        else {
            panic!("stato del programma errato");
        };
        let (memory, guard) = rest;
        let mut linux = Self::new(memory, files, processes);
        linux.guard = guard;
        linux
            .signals
            .actions
            .as_flattened_mut()
            .copy_from_slice(actions);
        if let Err(error) = linux.memory.connect_clock() {
            panic!("ora non leggibile: {error:?}");
        }
        let number = linux.processes.number;
        let shown = linux.shown(number);
        if tell != 0
            && let Ok(target) = linux.memory.write(tell, 4)
        {
            target.copy_from_slice(&(shown as u32).to_le_bytes());
        }
        let state = ThreadState {
            clear,
            data,
            stack: [start, options, size],
            ..linux.new_thread(number, blocked)
        };
        linux.publish();
        LINUX.store(Box::into_raw(Box::new(linux)), Ordering::Relaxed);
        // SAFETY: i registri sono quelli dell'altro processo, e questo ha una copia della sua memoria.
        unsafe { run_thread(state, &Registers::from_words(registers)) }
    }

    fn create_thread(&mut self, registers: &Registers) -> Result<u64, Errno> {
        let [options, stack, parent, child, data, _] = registers.arguments;
        let has = |option| options & option != 0;
        if stack == 0 || self.original.is_some() {
            return Err(Errno::Invalid);
        }
        let threads = &self.signals.threads;
        let is_used = |number| threads.iter().any(|thread| thread.number.get() == number);
        let number = self.processes.new_number(is_used)?;
        for (option, address) in [(TELL_PARENT, parent), (TELL_CHILD, child)] {
            if has(option) {
                let target = self.memory.write(address, 4)?;
                target.copy_from_slice(&(number as u32).to_le_bytes());
            }
        }
        let blocked = self.thread.signals.blocked.get();
        let beginning = Box::new(Beginning {
            state: ThreadState {
                clear: if has(CLEAR_AT_END) { child } else { 0 },
                data: if has(SET_DATA) { data } else { 0 },
                ..self.new_thread(number, blocked)
            },
            registers: Registers {
                value: 0,
                stack,
                ..*registers
            },
        });
        let beginning = Box::into_raw(beginning);
        let argument = beginning.expose_provenance();
        // SAFETY: il valore passa al nuovo thread, che è il solo a usarlo.
        let result = unsafe { thread::Thread::start(CALL_STACK_PAGES, begin_thread, argument) };
        if result.is_err() {
            // SAFETY: il thread non esiste: il valore è ancora di questo.
            drop(unsafe { Box::from_raw(beginning) });
            self.signals.threads.pop();
            return Err(Errno::TryAgain);
        }
        self.threads += 1;
        Ok(number)
    }

    /// Il thread finisce mentre altri proseguono.
    fn leave(&mut self) {
        self.threads -= 1;
        self.remove_thread();
        let address = self.thread.clear;
        // L'indirizzo potrebbe non esistere più.
        if address != 0
            && let Ok(target) = self.memory.write(address, 4)
        {
            target.fill(0);
            self.futexes.wake(address, 1, u32::MAX);
        }
    }

    fn futex(&mut self, arguments: [u64; 6]) -> Result<u64, Errno> {
        const PRIVATE: u64 = 128;
        const DATE: u64 = 256;
        const WAIT: u64 = 0;
        const WAKE: u64 = 1;
        const MOVE: u64 = 3;
        const COMPARE_AND_MOVE: u64 = 4;
        const WAKE_AND_CHANGE: u64 = 5;
        const WAIT_WITH_BITS: u64 = 9;
        const WAKE_WITH_BITS: u64 = 10;
        let [address, operation, value, time, target, last] = arguments;
        let is_date = operation & DATE != 0;
        let operation = operation & !(PRIVATE | DATE);
        let bits = match operation {
            WAIT_WITH_BITS | WAKE_WITH_BITS => last as u32,
            _ => u32::MAX,
        };
        if !address.is_multiple_of(4) || bits == 0 {
            return Err(Errno::Invalid);
        }
        let count = u64::from(value as u32);
        // Chi attende può essere in un altro processo solo nella memoria in comune, e se il programma non lo esclude.
        let is_shared =
            |memory: &Memory, address| arguments[1] & PRIVATE == 0 && memory.is_shared(address);
        let current = |memory: &Memory, expected: u64| {
            let bytes = memory.read(address, 4)?;
            Ok(bytes == (expected as u32).to_le_bytes())
        };
        match operation {
            WAIT | WAIT_WITH_BITS => {
                let is_equal = current(&self.memory, value)?;
                let deadline = self.thread.progress.deadline(|| {
                    if time == 0 {
                        return Ok(None);
                    }
                    let time = duration(self.memory.read_words(time)?)?;
                    Ok(Some(if operation == WAIT {
                        time
                    } else {
                        time.saturating_sub(clock(if is_date { 0 } else { 1 })?)
                    }))
                })?;
                let thread = &mut self.thread;
                if is_shared(&self.memory, address) {
                    self.pause = thread.wait_shared(address, value as u32, is_equal, deadline)?;
                    return Ok(0);
                }
                self.pause = self
                    .futexes
                    .wait(thread, address, bits, is_equal, deadline)?;
                Ok(0)
            }
            WAKE | WAKE_WITH_BITS => Ok(self.wake(address, is_shared, count, bits)),
            MOVE | COMPARE_AND_MOVE => {
                if operation == COMPARE_AND_MOVE && !current(&self.memory, last)? {
                    return Err(Errno::TryAgain);
                }
                if is_shared(&self.memory, address) {
                    // Chi riprende senza motivo controlla e torna ad attendere, da solo.
                    return Ok(self.wake(address, is_shared, u64::MAX, bits));
                }
                let woken = self.futexes.wake(address, count, bits);
                Ok(woken + self.futexes.move_to(address, time, target))
            }
            WAKE_AND_CHANGE => {
                let rule = WakeRule::decode(last as u32)?;
                let old = self.memory.exchange(target, |old| rule.apply(old))?;
                let mut woken = self.wake(address, is_shared, count, bits);
                if rule.is_met(old) {
                    woken += self.wake(target, is_shared, u64::from(time as u32), bits);
                }
                Ok(woken)
            }
            _ => Err(self.refuse(number::FUTEX)),
        }
    }

    /// Risveglia al massimo `count` attese su un indirizzo.
    fn wake(
        &mut self,
        address: u64,
        is_shared: impl Fn(&Memory, u64) -> bool,
        count: u64,
        bits: u32,
    ) -> u64 {
        if !is_shared(&self.memory, address) {
            return self.futexes.wake(address, count, bits);
        }
        match (count, self.memory.word(address)) {
            (0, _) | (_, Err(_)) => 0,
            (count, Ok(word)) => nova_rt::thread::wake_up_to(word, count),
        }
    }

    /// Da qui il thread fa la parte di un nuovo processo, che condivide la memoria ma non i file.
    fn split(&mut self, registers: &mut Registers, stack: u64) {
        let is_clone = registers.value == number::CLONE;
        let options = if is_clone { registers.arguments[0] } else { 0 };
        // Un processo nuovo che ne crea un altro prima di eseguire un programma: nessuno ne ha bisogno.
        if self.original.is_some() {
            registers.value = encode(Err(self.refuse(number::VFORK)));
            return;
        }
        let new = match self.processes.reserve(self.guard.is_isolated) {
            Ok(new) => new,
            Err(error) => {
                registers.value = encode(Err(error));
                return;
            }
        };
        self.original = Some(Box::new(Original {
            thread: new,
            registers: *registers,
            files: self.files.save(),
            actions: self.signals.actions,
            blocked: self.thread.signals.blocked.get(),
            pending: [self.signals.pending, self.thread.signals.pending.get()],
            number: self.processes.number,
            number_of_thread: self.thread.number,
            parent: self.processes.parent,
            data: self.thread.data,
            shares_root: options & SHARES_ROOT != 0,
            loses_files: false,
        }));
        self.processes.parent = self.processes.number;
        self.processes.number = new;
        self.thread.number = new;
        if options & SET_DATA != 0 {
            let result = self.set_thread_data(SET_FS, registers.arguments[4]);
            if let Err(error) = result
                && let Some(original) = self.original.take()
            {
                self.processes.forget(self.processes.number);
                self.join(*original, registers);
                registers.value = encode(Err(error));
                return;
            }
        }
        registers.value = 0;
        if stack != 0 {
            registers.stack = stack;
        }
    }

    /// Il thread torna all'originale, che trova il numero del nuovo processo come risultato.
    fn join(&mut self, original: Original, registers: &mut Registers) {
        *registers = original.registers;
        registers.value = self.processes.number;
        self.files.restore(original.files);
        self.signals.actions = original.actions;
        self.thread.signals.blocked.set(original.blocked);
        let [process, thread] = original.pending;
        self.signals.pending = process;
        self.thread.signals.pending.set(thread);
        self.thread.number = original.number_of_thread;
        self.processes.number = original.number;
        self.processes.parent = original.parent;
        if self.thread.data != original.data {
            // Era valido prima, e nessuno ha potuto togliere quella memoria se non il programma stesso.
            let _ = self.set_thread_data(SET_FS, original.data);
        }
        if original.loses_files {
            self.files.detach();
        }
        announce_join();
    }

    fn end(&mut self, status: Status, registers: &mut Registers) {
        match self.original.take() {
            Some(original) => {
                self.processes.add_ended(self.processes.number, status);
                self.join(*original, registers);
            }
            None => {
                if matches!(status, Status::Code(_)) {
                    self.files.finish_sounds();
                }
                nova_rt::exit(status.code())
            }
        }
    }

    /// Avvia il nuovo processo al posto della parte che questo thread stava recitando, e torna all'originale.
    fn replace(
        &mut self,
        original: Box<Original>,
        path: &[u8],
        content: Result<Content<'_>, Errno>,
        registers: &mut Registers,
    ) -> Result<(), Errno> {
        // Il nuovo programma non avrebbe il filtro di questo processo.
        if self.guard.has_filters() || self.files.is_detached() {
            self.original = Some(original);
            return Err(Errno::Permission);
        }
        let isolation = Isolation {
            is_isolated: self.guard.is_isolated,
            has_network: true,
        };
        let new = self.processes.number;
        // Chi lo avvia è l'originale.
        self.processes.number = original.number;
        let sets = [self.signals.ignored(), self.thread.signals.blocked.get()];
        let files = &mut self.files;
        let result = content.and_then(|content| {
            self.processes
                .start(new, path, content, files, sets, isolation)
        });
        self.processes.number = new;
        if let Err(error) = result {
            self.original = Some(original);
            return Err(error);
        }
        self.join(*original, registers);
        Ok(())
    }

    fn execute(&mut self, registers: &mut Registers) -> Result<(), Errno> {
        let [path, arguments, variables, ..] = registers.arguments;
        // Gli altri thread dovrebbero sparire, ma nessuno può fermarli.
        if self.threads > 1 && self.original.is_none() {
            return Err(self.refuse(number::EXECVE));
        }
        // Il nuovo processo non saprebbe più quale programma o file indica un collegamento.
        let path = self.files.follow(self.path(HERE, path)?);
        let arguments = self.texts(arguments)?;
        let variables = self.texts(variables)?;
        let image = load::examine(&mut self.files, path.clone(), arguments.clone());
        // Il pacchetto può avere il suo, che allora vale.
        if matches!(image, Err(Refusal::NotFound))
            && path == DIALOGS_PATH
            && Dialog::parse(&arguments).is_some()
            && let Some(original) = self.original.take()
        {
            let chooser = self.files.choose_file();
            let content = chooser.map(|chooser| Content::Dialog {
                arguments: &arguments,
                chooser,
            });
            return self.replace(original, &path, content, registers);
        }
        let image = image.map_err(|refusal| match refusal {
            Refusal::NotFound => Errno::NotFound,
            Refusal::Unreadable => Errno::Access,
            _ => Errno::NotProgram,
        })?;
        if let Some(original) = self.original.take() {
            let content = image.close(&mut self.files).map(|()| Content::Program {
                arguments: &arguments,
                variables: &variables,
            });
            return self.replace(original, &path, content, registers);
        }

        // Il programma prende il posto di questo. Da qui non si può tornare indietro.
        let result = self
            .memory
            .clear()
            .map_err(|_| Refusal::Memory)
            .and_then(|()| image.load(&variables, &mut self.files));
        let (memory, entry) = match result {
            Ok(loaded) => loaded,
            Err(refusal) => {
                self.files.report(refusal.text());
                nova_rt::exit(Status::Signal(KILL as u8).code())
            }
        };
        self.memory = memory;
        self.files.close_on_exec();
        self.reset_signals();
        self.guard.start_program();
        *registers = Registers::new(entry);
        Ok(())
    }

    /// Elenco di testi terminato da un indirizzo nullo.
    fn texts(&self, mut address: u64) -> Result<Vec<Vec<u8>>, Errno> {
        /// Byte di ogni testo, come su Linux, e di tutto l'elenco.
        const LONGEST: usize = 128 * 1024;
        const TOTAL: usize = 1 << 20;
        let mut texts = Vec::new();
        let mut total = 0;
        if address == 0 {
            return Ok(texts);
        }
        loop {
            let [text] = self.memory.read_words(address)?;
            if text == 0 {
                return Ok(texts);
            }
            let text = self
                .memory
                .read_text(text, LONGEST)?
                .ok_or(Errno::TooLong)?;
            total += text.len() + 8;
            if total > TOTAL {
                return Err(Errno::TooLong);
            }
            texts.push(text);
            address = address.checked_add(8).ok_or(Errno::Fault)?;
        }
    }

    fn wait(&mut self, wanted: u64, status: u64, options: u64, usage: u64) -> Result<u64, Errno> {
        const DO_NOT_WAIT: u64 = 1;
        const STOPPED: u64 = 2;
        const RESUMED: u64 = 8;
        // Un numero negativo indica un gruppo, e tutti i processi appartengono allo stesso.
        let wanted = u64::try_from(wanted as i32)
            .ok()
            .filter(|wanted| *wanted != 0);
        let waits = options & DO_NOT_WAIT == 0;
        let accepts = |status| match status {
            Status::Stopped(_) => options & STOPPED != 0,
            Status::Resumed => options & RESUMED != 0,
            _ => false,
        };
        let (number, value) = match self.processes.check(wanted, true, false, accepts)? {
            Check::Ended(number, value) => (number, value),
            Check::Running(_) if !waits => return Ok(0),
            Check::Running(handles) => {
                self.pause = Some(Pause::new(Event::Handles(handles), None));
                return Ok(0);
            }
        };
        if status != 0 {
            let target = self.memory.write(status, 4)?;
            target.copy_from_slice(&value.to_le_bytes());
        }
        if usage != 0 {
            self.memory.write_words(usage, &[0; 18])?;
        }
        Ok(number)
    }

    /// `waitid`, che descrive ciò che è successo come un segnale e può lasciarlo da raccogliere.
    fn wait_and_describe(&mut self, arguments: [u64; 6]) -> Result<u64, Errno> {
        const DO_NOT_WAIT: u64 = 1;
        const STOPPED: u64 = 2;
        const ENDED: u64 = 4;
        const RESUMED: u64 = 8;
        const KEEP: u64 = 0x0100_0000;
        let [kind, wanted, information, options, usage, _] = arguments;
        if options & !(DO_NOT_WAIT | STOPPED | ENDED | RESUMED | KEEP) != 0
            || options & (STOPPED | ENDED | RESUMED) == 0
        {
            return Err(Errno::Invalid);
        }
        let wanted = match kind {
            // Tutti i processi appartengono allo stesso gruppo.
            0 | 2 => None,
            1 => Some(wanted),
            _ => return Err(Errno::Invalid),
        };
        let accepts = |status| match status {
            Status::Stopped(_) => options & STOPPED != 0,
            Status::Resumed => options & RESUMED != 0,
            _ => false,
        };
        let keeps = options & KEEP != 0;
        let check = (self.processes).check(wanted, options & ENDED != 0, keeps, accepts)?;
        let words = match check {
            Check::Ended(number, value) => {
                let (code, status) = match value.to_le_bytes() {
                    [0xff, 0xff, ..] => (6, 18),
                    [0x7f, signal, ..] => (5, signal),
                    [0, code, ..] => (1, code),
                    [signal, ..] => (2, signal & 0x7f),
                };
                [signals::CHILD, code, number, status.into()]
            }
            Check::Running(_) if options & DO_NOT_WAIT != 0 => [0; 4],
            Check::Running(handles) => {
                self.pause = Some(Pause::new(Event::Handles(handles), None));
                return Ok(0);
            }
        };
        if information != 0 {
            self.memory.write_words(information, &words)?;
        }
        if usage != 0 {
            self.memory.write_words(usage, &[0; 18])?;
        }
        Ok(0)
    }

    fn answer(&mut self, call: u64, arguments: [u64; 6]) -> Result<u64, Errno> {
        let [first, second, third, fourth, fifth, sixth] = arguments;
        match call {
            number::READ => self.read(first, second, third),
            number::WRITE => self.write(first, second, third),
            number::READV => self.every_part(first, second, third, |linux, address, length, _| {
                linux.read(first, address, length)
            }),
            number::WRITEV => self.every_part(first, second, third, |linux, address, length, _| {
                linux.write(first, address, length)
            }),
            number::PREAD64 => self.read_at(first, second, third, fourth),
            number::PWRITE64 => self.write_at(first, second, third, fourth),
            // Chi le usa sa fare a meno delle opzioni.
            number::PREADV2 | number::PWRITEV2 if sixth != 0 => Err(Errno::NotSupported),
            number::PREADV2 if fourth == NO_POSITION => self.answer(number::READV, arguments),
            number::PWRITEV2 if fourth == NO_POSITION => self.answer(number::WRITEV, arguments),
            number::PREADV | number::PREADV2 => {
                self.every_part(first, second, third, |linux, address, length, done| {
                    linux.read_at(first, address, length, fourth.wrapping_add(done))
                })
            }
            number::PWRITEV | number::PWRITEV2 => {
                self.every_part(first, second, third, |linux, address, length, done| {
                    linux.write_at(first, address, length, fourth.wrapping_add(done))
                })
            }
            number::LSEEK => self.files.seek(first, second.cast_signed(), third),
            number::CLOSE => self.files.close(first).map(|()| 0),
            number::CLOSE_RANGE => {
                /// Riguarda i thread, che qui hanno sempre gli stessi descrittori.
                const SEPARATE: u64 = 2;
                const ON_EXEC: u64 = 4;
                if third & !(SEPARATE | ON_EXEC) != 0 || first as u32 > second as u32 {
                    return Err(Errno::Invalid);
                }
                self.files.close_range(first, second, third & ON_EXEC != 0);
                Ok(0)
            }
            number::DUP => self.files.duplicate(first, 0, false),
            number::DUP2 if first == second => self.files.get(first).map(|_| first),
            number::DUP2 => self.files.duplicate_to(first, second, false),
            number::DUP3 if first == second => Err(Errno::Invalid),
            number::DUP3 => {
                let closes = third & flags::CLOSE_ON_EXEC != 0;
                self.files.duplicate_to(first, second, closes)
            }
            number::PIPE => self.pipe(first, 0),
            number::PIPE2 => self.pipe(first, second),
            number::SOCKET => self.create_socket(first, second, third),
            number::SOCKETPAIR => self.pair(first, second, fourth),
            number::CONNECT => self.connect(first, second, third),
            number::BIND => self.bind(first, second, third),
            number::LISTEN => self.listen_on(first),
            number::ACCEPT => self.accept(first, second, third, 0),
            number::ACCEPT4 => self.accept(first, second, third, fourth),
            number::SENDTO => self.send_to(arguments),
            number::RECVFROM => self.receive_from(arguments),
            number::SENDMSG => self.send_header(first, second, third),
            number::SENDMMSG => self.send_headers(first, second, third, fourth),
            number::RECVMSG => self.receive_header(first, second, third),
            number::SHUTDOWN => self.shut_down(first, second),
            number::GETSOCKNAME => self.socket_name(first, second, third, false),
            number::GETPEERNAME => self.socket_name(first, second, third, true),
            number::SETSOCKOPT => self.set_socket_option(first, [second, third], fourth, fifth),
            number::GETSOCKOPT => self.socket_option(first, [second, third], fourth, fifth),

            number::OPEN => self.open(HERE, first, second),
            number::OPENAT => self.open(first, second, third),
            number::CREAT => {
                let options = flags::WRITE_ONLY | flags::CREATE | flags::TRUNCATE;
                self.open(HERE, first, options)
            }
            number::STAT => self.describe(HERE, first, second, 0),
            number::LSTAT => self.describe(HERE, first, second, NO_FOLLOW),
            number::FSTAT => {
                let record = self.files.describe(first)?;
                self.memory.write_words(second, &record.stat()).map(|()| 0)
            }
            number::NEWFSTATAT => self.describe(first, second, third, fourth),
            number::STATX => {
                let record = self.record(first, second, third)?;
                self.memory.write_words(fifth, &record.statx()).map(|()| 0)
            }
            // Il servizio dei file decide a ogni operazione: qui si sa solo se il file esiste.
            number::ACCESS => self.record(HERE, first, 0).map(|_| 0),
            number::FACCESSAT | number::FACCESSAT2 => self.record(first, second, 0).map(|_| 0),
            // NOVA OS non ha permessi per file e aggiorna da sé le date: la richiesta non ha effetto.
            number::CHMOD => self.record(HERE, first, 0).map(|_| 0),
            // Solo un consiglio su come il file sarà letto.
            number::FADVISE64 => self.files.get(first).map(|_| 0),
            number::FCHMOD => self.files.get(first).map(|_| 0),
            number::FCHMODAT => self.record(first, second, 0).map(|_| 0),
            number::UTIMENSAT if second == 0 => self.files.get(first).map(|_| 0),
            number::UTIMENSAT => self.record(first, second, fourth).map(|_| 0),
            // I file di NOVA OS non hanno attributi, come quelli di una chiavetta su Linux. Chi salva copia quelli del
            // vecchio file, e con `ENOSYS` rinuncerebbe a salvare.
            number::LISTXATTR | number::LLISTXATTR => self.record(HERE, first, 0).map(|_| 0),
            number::FLISTXATTR => self.files.get(first).map(|_| 0),
            number::FSETXATTR | number::FGETXATTR | number::FREMOVEXATTR => {
                self.files.get(first).and(Err(Errno::NotSupported))
            }
            number::SETXATTR
            | number::LSETXATTR
            | number::GETXATTR
            | number::LGETXATTR
            | number::REMOVEXATTR
            | number::LREMOVEXATTR => self.record(HERE, first, 0).and(Err(Errno::NotSupported)),
            number::UMASK => Ok(0o022),
            // I dischi di NOVA OS non hanno collegamenti, come quelli FAT su Linux: chi li crea copia o rinomina.
            // Fanno eccezione quelli di [`Files::link`].
            number::LINK => self.record(HERE, first, 0).and(Err(Errno::Permission)),
            number::LINKAT => self.record(first, second, 0).and(Err(Errno::Permission)),
            number::SYMLINK => self.link(first, HERE, second),
            number::SYMLINKAT => self.link(first, second, third),
            number::STATFS => {
                self.record(HERE, first, 0)?;
                let path = self.path(HERE, first)?;
                self.describe_disk(&path, second)
            }
            number::FSTATFS => {
                let path = self.files.get(first)?.path().to_vec();
                self.describe_disk(&path, second)
            }
            number::READLINK => self.read_link(HERE, first, second, third),
            number::READLINKAT => self.read_link(first, second, third, fourth),
            number::GETDENTS64 => {
                let limit = third.min(1 << 20);
                // Prima di avanzare tra gli elementi.
                self.memory.write(second, limit)?;
                let entries = self.files.list(first, limit as usize)?;
                let length = entries.len() as u64;
                self.memory.write(second, length)?.copy_from_slice(&entries);
                Ok(length)
            }
            number::GETCWD => {
                let mut path = self.files.paths.current.clone();
                path.push(0);
                let length = path.len() as u64;
                if second < length {
                    return Err(Errno::Range);
                }
                self.memory.write(first, length)?.copy_from_slice(&path);
                Ok(length)
            }
            number::CHDIR => {
                let path = self.path(HERE, first)?;
                self.files.set_directory(path).map(|()| 0)
            }
            number::FCHDIR => {
                let path = self.files.directory(first)?;
                self.files.set_directory(path).map(|()| 0)
            }
            number::MKDIR => self.create_directory(HERE, first),
            number::MKDIRAT => self.create_directory(first, second),
            number::RMDIR => self.remove(HERE, first, true),
            number::UNLINK => self.remove(HERE, first, false),
            number::UNLINKAT => {
                const DIRECTORY: u64 = 0x200;
                self.remove(first, second, third & DIRECTORY != 0)
            }
            number::RENAME => self.rename(HERE, first, HERE, second, false),
            number::RENAMEAT => self.rename(first, second, third, fourth, false),
            // Le varianti, come lo scambio di due file, non esistono.
            number::RENAMEAT2 => {
                /// Non sostituisce la destinazione.
                const NEW: u64 = 1;
                if fifth & !NEW != 0 {
                    return Err(Errno::Invalid);
                }
                self.rename(first, second, third, fourth, fifth == NEW)
            }
            number::TRUNCATE => {
                let path = self.path(HERE, first)?;
                let file = self.files.open(path, flags::WRITE_ONLY)?;
                let result = self.files.set_length(file, second);
                self.files.close(file)?;
                result.map(|()| 0)
            }
            number::FTRUNCATE => {
                if let Some((file, _)) = self.files.get(first)?.memory_to_write()? {
                    return file.set_length(second).map(|()| 0);
                }
                self.files.set_length(first, second).map(|()| 0)
            }
            number::MEMFD_CREATE => self.create_memory(first, second),
            number::FSYNC | number::FDATASYNC => self.files.sync(first).map(|()| 0),
            number::SYNC => self.files.sync_all().map(|()| 0),
            number::POLL => self.poll(first, second, Self::milliseconds(third)),
            number::PPOLL => {
                self.block_with(fourth)?;
                let timeout = self.optional_time(third)?;
                self.poll(first, second, timeout)
            }
            number::SELECT => {
                let timeout = match fifth {
                    0 => None,
                    _ => {
                        let [seconds, microseconds] = self.memory.read_words(fifth)?;
                        Some(duration([seconds, microseconds.saturating_mul(1000)])?)
                    }
                };
                self.select(first, [second, third, fourth], timeout)
            }
            number::PSELECT6 => {
                if sixth != 0 {
                    let [set] = self.memory.read_words(sixth)?;
                    self.block_with(set)?;
                }
                let timeout = self.optional_time(fifth)?;
                self.select(first, [second, third, fourth], timeout)
            }
            number::EPOLL_CREATE => self.create_poll(0),
            number::EPOLL_CREATE1 => self.create_poll(first),
            number::EPOLL_CTL => self.change_poll(first, second, third, fourth),
            number::EPOLL_WAIT => {
                self.wait_for_events(first, second, third, Self::milliseconds(fourth))
            }
            number::EPOLL_PWAIT => {
                self.block_with(fifth)?;
                self.wait_for_events(first, second, third, Self::milliseconds(fourth))
            }
            number::EPOLL_PWAIT2 => {
                self.block_with(fifth)?;
                let timeout = self.optional_time(fourth)?;
                self.wait_for_events(first, second, third, timeout)
            }
            number::EVENTFD => self.create_counter(first, 0),
            number::TIMERFD_CREATE => self.create_timer(first, second),
            number::TIMERFD_SETTIME => self.change_timer([first, second, third, fourth]),
            number::TIMERFD_GETTIME => self.read_timer(first, second),
            number::INOTIFY_INIT => self.files.create_watcher(0),
            number::INOTIFY_INIT1 => self.files.create_watcher(first),
            number::INOTIFY_ADD_WATCH => self.add_watch(first, second, third),
            number::INOTIFY_RM_WATCH => self.remove_watch(first, second),
            number::EVENTFD2 => self.create_counter(first, second),
            number::IOCTL => self.control_device(first, second, third),
            number::FCNTL => self.control(first, second, third),
            number::FLOCK => self.lock_whole(first, second),

            number::MMAP if fourth & ANONYMOUS == 0 => self.map_file(arguments),
            number::MMAP if fourth & SHARING != PRIVATE && third & EXECUTE == 0 => {
                // La vedranno anche le copie di questo processo.
                self.memory
                    .show(&MemoryFile::new()?, 0, [first, second, third, fourth])
            }
            number::MMAP => self.memory.map(arguments),
            number::MUNMAP => self.memory.unmap(first, second),
            number::MPROTECT => self.memory.change(first, second, third),
            number::MREMAP => self.memory.resize(arguments),
            number::MADVISE => self.memory.advise(first, second, third),
            number::BRK => Ok(self.memory.set_heap_end(first)),

            number::CLOCK_GETTIME => self.write_time(second, clock(first)?),
            number::CLOCK_GETRES => {
                clock(first)?;
                match second {
                    0 => Ok(0),
                    _ => self.write_time(second, Duration::from_nanos(1)),
                }
            }
            number::GETTIMEOFDAY => {
                let now = clock(0)?;
                let words = [now.as_secs(), u64::from(now.subsec_micros())];
                if first != 0 {
                    self.memory.write_words(first, &words)?;
                }
                Ok(0)
            }
            number::TIME => {
                let now = clock(0)?.as_secs();
                if first != 0 {
                    self.memory.write_words(first, &[now])?;
                }
                Ok(now)
            }
            number::NANOSLEEP => self.sleep(1, false, first),
            number::CLOCK_NANOSLEEP => self.sleep(first, second & 1 != 0, third),
            number::SCHED_YIELD => {
                nova_rt::yield_now();
                Ok(0)
            }

            number::EXIT | number::EXIT_GROUP => {
                self.ending = Some(Status::Code(first as u8));
                Ok(0)
            }
            number::WAIT4 => self.wait(first, second, third, fourth),
            number::WAITID => self.wait_and_describe(arguments),
            number::GETPID => Ok(self.shown(self.processes.number)),
            number::GETTID => Ok(self.shown(self.thread.number)),
            number::SET_TID_ADDRESS => {
                self.thread.clear = first;
                Ok(self.shown(self.thread.number))
            }
            number::FUTEX => self.futex(arguments),
            // Il primo non vede chi lo ha avviato.
            number::GETPPID if self.guard.is_first => Ok(0),
            number::GETPPID => Ok(self.processes.parent),
            number::SETSID => {
                self.set_group(0, 0)?;
                Ok(self.shown(self.processes.number))
            }
            number::GETPGRP => self.group(0),
            number::GETPGID => self.group(first),
            number::GETSID => Ok(self.session()),
            number::SETPGID => self.set_group(first, second),
            number::GETUID | number::GETGID | number::GETEUID | number::GETEGID => Ok(USER),
            number::GETRESUID | number::GETRESGID => {
                let user = (USER as u32).to_le_bytes();
                for address in [first, second, third] {
                    self.memory.write(address, 4)?.copy_from_slice(&user);
                }
                Ok(0)
            }
            number::ARCH_PRCTL => self.set_thread_data(first, second),
            // Riguarda i blocchi lasciati da un thread interrotto, che qui non esistono.
            number::SET_ROBUST_LIST => Ok(0),
            number::PRCTL => self.control_process(arguments),
            number::SECCOMP => self.control_filters(first, second, third),
            number::UNSHARE => self.isolate(first),
            number::CHROOT => self.change_root(first),
            number::CAPGET => self.privileges(first, second, false),
            number::CAPSET => self.privileges(first, second, true),
            // Un processo ha solo la priorità normale. Linux conta all'indietro da 20.
            number::GETPRIORITY => Ok(20),
            number::SCHED_GETSCHEDULER => Ok(0),
            number::SCHED_GETPARAM => {
                self.memory.write(second, 4)?.fill(0);
                Ok(0)
            }
            number::SCHED_GETAFFINITY => {
                if second < 8 {
                    return Err(Errno::Invalid);
                }
                let count = nova_rt::process::own_usage().map_or(1, |usage| usage.processors);
                let mask = u64::MAX >> (64 - count.clamp(1, 64));
                self.memory.write_words(third, &[mask]).map(|()| 8)
            }
            number::GETRUSAGE => self.write_usage(first, second),
            number::SYSINFO => self.describe_computer(first),
            // Lo spazio non si può riservare. Le librerie C, con questo errore, lo occupano scrivendo.
            number::FALLOCATE => self.reserve(first, second, third, fourth),
            number::UNAME => self.describe_system(first),
            number::GETRLIMIT => self.limit(first, 0, second),
            number::SETRLIMIT => self.limit(first, second, 0),
            number::PRLIMIT64 if first != 0 && self.meant(first) != self.processes.number => {
                Err(Errno::Permission)
            }
            number::PRLIMIT64 => self.limit(second, third, fourth),
            number::GETRANDOM => {
                let target = self.memory.write(first, second.min(1 << 20))?;
                nova_rt::random(target).map_err(|_| Errno::NoCall)?;
                Ok(target.len() as u64)
            }

            number::RT_SIGACTION => self.set_action(first, second, third),
            number::RT_SIGPROCMASK => self.block_signals(first, second, third),
            number::RT_SIGPENDING => self.write_pending(first),
            number::RT_SIGTIMEDWAIT => self.take_signal(arguments),
            number::RT_SIGSUSPEND => self.wait_for_signal(Some(first)),
            number::PAUSE => self.wait_for_signal(None),
            number::ALARM => Ok(self.set_alarm(first)),
            number::SETITIMER => self.control_timer(first, second, third),
            number::GETITIMER => self.control_timer(first, 0, second),
            number::KILL => self.send_signal(self.meant(first), second),
            number::TKILL => self.send_to_thread(self.meant(first), second),
            number::TGKILL if self.meant(first) == self.processes.number => {
                self.send_to_thread(self.meant(second), third)
            }
            number::TGKILL => Err(Errno::Search),
            // Le librerie le provano a ogni avvio e, se mancano, usano quelle di prima.
            number::RSEQ | number::CLONE3 | number::PIDFD_OPEN => Err(Errno::NoCall),
            _ => Err(self.refuse(call)),
        }
    }

    /// Segnala una sola volta ogni chiamata che manca.
    fn refuse(&mut self, call: u64) -> Errno {
        let index = usize::try_from(call).map_or(NUMBERS, |call| call.min(NUMBERS));
        if !core::mem::replace(&mut self.reported[index], true) {
            let name = name(call).unwrap_or("sconosciuta");
            let _ = log_format(format_args!(
                "Chiamata di Linux non supportata: {name} ({call})"
            ));
        }
        Errno::NoCall
    }

    fn read_file(
        &mut self,
        file: u64,
        address: u64,
        length: u64,
        waits: bool,
    ) -> Result<u64, Errno> {
        let open = self.files.get(file)?;
        if let Source::Terminal(terminal) = &open.source {
            let terminal = Rc::clone(terminal);
            return self.read_terminal(&terminal, open, address, length, waits);
        }
        if let Source::Watcher(_) = &open.source {
            self.files.look();
        }
        let target = self.memory.write(address, length)?;
        match self.files.read(file, target) {
            Err(Errno::TryAgain) if open.waits() && waits => {
                let timeout = open.timeout(false);
                let deadline = self.thread.progress.deadline(|| Ok(timeout))?;
                if is_past(deadline) {
                    return Err(Errno::TryAgain);
                }
                self.pause = Some(Files::pause(vec![(open, INPUT)], deadline));
                Ok(0)
            }
            result => result.map(|count| count as u64),
        }
    }

    /// Un flusso che può attendere riceve tutto, anche in più riprese.
    fn write_file(
        &mut self,
        file: u64,
        address: u64,
        length: u64,
        waits: bool,
    ) -> Result<u64, Errno> {
        let open = self.files.get(file)?;
        // Prima di trasferire qualcosa.
        let data = self.memory.read(address, length)?;
        if let Some((file, position)) = open.memory_to_write()? {
            let count = file.write(position.get(), data)? as u64;
            position.set(position.get() + count);
            return Ok(count);
        }
        if let Source::Local(_) = &open.source {
            let data = data.to_vec();
            return self.send_local(&open, &data, Vec::new());
        }
        let mut done = self.thread.progress.done;
        loop {
            let source = self.memory.read(address + done, length - done)?;
            let result = match &open.source {
                Source::Link(link) => {
                    self.files.count(&open, 1);
                    link.send(source, Vec::new(), self.processes.number)
                }
                _ => self.files.write(file, source),
            };
            match result {
                Ok(count) if open.waits() && waits => {
                    done += count as u64;
                    if done == length || count == 0 {
                        break Ok(done);
                    }
                }
                Err(Errno::TryAgain) if open.waits() && waits => {
                    let timeout = open.timeout(true);
                    let deadline = self.thread.progress.deadline(|| Ok(timeout))?;
                    if is_past(deadline) {
                        break if done > 0 {
                            Ok(done)
                        } else {
                            Err(Errno::TryAgain)
                        };
                    }
                    self.thread.progress.done = done;
                    self.pause = Some(Files::pause(vec![(open, OUTPUT)], deadline));
                    return Ok(0);
                }
                Err(_) if done > 0 => break Ok(done),
                result => break result.map(|count| count as u64),
            }
        }
    }

    /// Un file senza nome, che esiste solo in memoria.
    fn create_memory(&mut self, name: u64, options: u64) -> Result<u64, Errno> {
        const CLOSE_ON_EXEC: u64 = 1;
        /// Permette di vietare le modifiche. Due opzioni riguardano l'esecuzione, qui mai possibile.
        const HARMLESS: u64 = 2 | 8 | 0x10;
        if options & !(CLOSE_ON_EXEC | HARMLESS) != 0 {
            return Err(Errno::Invalid);
        }
        self.memory.read_path(name)?;
        let source = Source::Memory(MemoryFile::new()?, Cell::new(0));
        let closes = options & CLOSE_ON_EXEC != 0;
        self.files
            .add(source, if closes { flags::CLOSE_ON_EXEC } else { 0 })
    }

    /// Riserva spazio. Solo un file in memoria sa farlo.
    fn reserve(&mut self, file: u64, mode: u64, start: u64, length: u64) -> Result<u64, Errno> {
        let open = self.files.get(file)?;
        let Some((file, _)) = open.memory_to_write()? else {
            return Err(Errno::NotSupported);
        };
        if mode != 0 {
            return Err(Errno::NotSupported);
        }
        let end = start.checked_add(length).ok_or(Errno::TooLarge)?;
        if end > file.length() {
            file.set_length(end)?;
        }
        Ok(0)
    }

    fn read(&mut self, file: u64, address: u64, length: u64) -> Result<u64, Errno> {
        self.read_file(file, address, length, true)
    }

    fn read_at(
        &mut self,
        file: u64,
        address: u64,
        length: u64,
        position: u64,
    ) -> Result<u64, Errno> {
        let target = self.memory.write(address, length)?;
        let count = self.files.read_at(file, position, target)?;
        Ok(count as u64)
    }

    fn write_at(
        &mut self,
        file: u64,
        address: u64,
        length: u64,
        position: u64,
    ) -> Result<u64, Errno> {
        let source = self.memory.read(address, length)?;
        if let Some((file, _)) = self.files.get(file)?.memory_to_write()? {
            return file.write(position, source).map(|count| count as u64);
        }
        let count = self.files.write_at(file, position, source)?;
        Ok(count as u64)
    }

    fn write(&mut self, file: u64, address: u64, length: u64) -> Result<u64, Errno> {
        let result = self.write_file(file, address, length, true);
        if result == Err(Errno::Pipe) {
            self.raise(PIPE);
        }
        result
    }

    /// Esegue l'operazione sulla prima parte non vuota di un elenco. Il programma ripete la chiamata per il
    /// resto, come dopo ogni trasferimento incompleto.
    fn first_part(
        &mut self,
        list: u64,
        count: u64,
        operation: impl FnOnce(&mut Self, u64, u64) -> Result<u64, Errno>,
    ) -> Result<u64, Errno> {
        if count > MAX_PARTS {
            return Err(Errno::Invalid);
        }
        for index in 0..count {
            let [address, length] = self.memory.read_words(list.wrapping_add(index * 16))?;
            if length != 0 {
                return operation(self, address, length);
            }
        }
        Ok(0)
    }

    /// Esegue l'operazione su ogni parte di un elenco, con i byte già trasferiti. Un file non fa mai attendere, e molti
    /// programmi contano sul trasferimento completo. Per il resto vale [`Self::first_part`].
    fn every_part(
        &mut self,
        file: u64,
        list: u64,
        count: u64,
        mut operation: impl FnMut(&mut Self, u64, u64, u64) -> Result<u64, Errno>,
    ) -> Result<u64, Errno> {
        let source = &self.files.get(file)?.source;
        if !files::is_ordinary(source) || count > MAX_PARTS {
            return self.first_part(list, count, |linux, address, length| {
                operation(linux, address, length, 0)
            });
        }
        let mut done = 0;
        for index in 0..count {
            let part = self.memory.read_words(list.wrapping_add(index * 16));
            let moved = part.and_then(|[address, length]| match length {
                0 => Ok((0, 0)),
                _ => Ok((operation(self, address, length, done)?, length)),
            });
            match moved {
                Ok((moved, length)) => {
                    done += moved;
                    if moved < length {
                        break;
                    }
                }
                Err(_) if done > 0 => break,
                Err(error) => return Err(error),
            }
        }
        Ok(done)
    }

    /// Percorso assoluto dal testo del programma. `base` è la cartella da cui parte, se è relativo.
    fn path(&self, base: u64, address: u64) -> Result<Vec<u8>, Errno> {
        let path = self.files.resolve(base, &self.memory.read_path(address)?)?;
        Ok(own_path(path, self.shown(self.processes.number)))
    }

    /// Contenuto di un file che descrive questo processo o il computer.
    fn system_file(&self, path: &[u8]) -> Result<Option<Vec<u8>>, Errno> {
        if !path.starts_with(b"/proc/") && !path.starts_with(b"/sys/") {
            return Ok(None);
        }
        if self.is_isolation_file(path, false) {
            return Ok(Some(Vec::new()));
        }
        if path == b"/proc/self/maps" {
            return Ok(Some(memory_map(self.memory.areas.all()).into_bytes()));
        }
        let usage = nova_rt::process::own_usage().map_err(|_| Errno::Io)?;
        let areas = self.memory.areas.all().iter();
        let pages = areas
            .map(|area| area.range.end - area.range.start)
            .sum::<u64>()
            / PAGE;
        let record = ProcessRecord {
            number: self.shown(self.processes.number),
            parent: self.processes.parent,
            group: self.group(0)?,
            session: self.session(),
            threads: self.threads,
            program: self.files.program(),
            present: usage.pages,
            // Tra quelle presenti ci sono anche le pagine del traduttore.
            pages: pages.max(usage.pages),
            time: usage.processor / 10_000_000,
            processors: usage.processors,
        };
        Ok(system_file(path, &record).map(String::into_bytes))
    }

    fn open(&mut self, base: u64, address: u64, options: u64) -> Result<u64, Errno> {
        let path = self.path(base, address)?;
        let Some(content) = self.system_file(&path)? else {
            if path == NEW_CONSOLE {
                return self.open_console(options);
            }
            return self.files.open(path, options);
        };
        if options & flags::ACCESS != 0 {
            if !self.is_isolation_file(&path, true) {
                return Err(Errno::Access);
            }
            return (self.files).add(Source::Null, options & flags::CLOSE_ON_EXEC);
        }
        let source = Source::Memory(MemoryFile::with_content(&content)?, Cell::new(0));
        self.files.add(source, options & flags::CLOSE_ON_EXEC)
    }

    fn pipe(&mut self, address: u64, options: u64) -> Result<u64, Errno> {
        let files = self.files.pipe(options)?;
        self.write_files(address, files)
    }

    fn write_files(&mut self, address: u64, files: [u64; 2]) -> Result<u64, Errno> {
        let words = [files[0] | files[1] << 32];
        self.memory.write_words(address, &words).inspect_err(|_| {
            for file in files {
                // Sono appena stati creati.
                let _ = self.files.close(file);
            }
        })?;
        Ok(0)
    }

    /// File indicato da un percorso, o da `base` se il percorso è vuoto e le opzioni lo permettono.
    fn record(&mut self, base: u64, address: u64, options: u64) -> Result<FileRecord, Errno> {
        const EMPTY_PATH: u64 = 0x1000;
        if options & EMPTY_PATH != 0 && (address == 0 || self.memory.read_path(address)?.is_empty())
        {
            return self.files.describe(base);
        }
        let path = self.path(base, address)?;
        // Una cartella per ogni thread: c'è chi li conta così.
        if path == b"/proc/self/task" {
            return Ok(FileRecord {
                links: self.threads as u32 + 2,
                ..files::container()
            });
        }
        if self.system_file(&path)?.is_some() {
            return Ok(files::record(FileKind::Regular, 0, 3, 0, 0));
        }
        self.files.describe_path(path, options & NO_FOLLOW == 0)
    }

    fn describe(
        &mut self,
        base: u64,
        address: u64,
        target: u64,
        options: u64,
    ) -> Result<u64, Errno> {
        let record = self.record(base, address, options)?;
        self.memory.write_words(target, &record.stat()).map(|()| 0)
    }

    fn read_link(
        &mut self,
        base: u64,
        address: u64,
        target: u64,
        length: u64,
    ) -> Result<u64, Errno> {
        let path = self.path(base, address)?;
        let link = self.files.read_link(path)?;
        let length = length.min(link.len() as u64);
        let target = self.memory.write(target, length)?;
        target.copy_from_slice(&link[..length as usize]);
        Ok(length)
    }

    fn link(&mut self, target: u64, base: u64, address: u64) -> Result<u64, Errno> {
        let target = self.memory.read_path(target)?;
        let path = self.path(base, address)?;
        self.files.link(target, path).map(|()| 0)
    }

    fn create_directory(&mut self, base: u64, address: u64) -> Result<u64, Errno> {
        let path = self.path(base, address)?;
        self.files.create_directory(&path).map(|()| 0)
    }

    fn remove(&mut self, base: u64, address: u64, is_directory: bool) -> Result<u64, Errno> {
        let path = self.path(base, address)?;
        self.files.remove(&path, is_directory).map(|()| 0)
    }

    fn rename(
        &mut self,
        base: u64,
        from: u64,
        other: u64,
        to: u64,
        is_new: bool,
    ) -> Result<u64, Errno> {
        let from = self.path(base, from)?;
        let to = self.path(other, to)?;
        self.files.rename(&from, &to, is_new).map(|()| 0)
    }

    /// Una copia del contenuto: le modifiche non arrivano al file, e quelle altrui non si vedono.
    fn map_file(&mut self, arguments: [u64; 6]) -> Result<u64, Errno> {
        const WRITE: u64 = 2;
        let [address, length, protection, options, file, position] = arguments;
        let access = Access::from_protection(protection).ok_or(Errno::Invalid)?;
        if let (Source::Pcm(pcm), 0) = (&self.files.get(file)?.source, position) {
            if length < pcm.memory_length()? {
                return Err(Errno::Invalid);
            }
            // Resta del programma: i campioni si copiano.
            let options = options & !SHARING | PRIVATE | ANONYMOUS;
            let start = self
                .memory
                .map([address, length, protection, options, 0, 0])?;
            pcm.set_memory(start);
            return Ok(start);
        }
        let is_shared = options & SHARING != PRIVATE;
        let open = self.files.get(file)?;
        let is_read_only = open.flags() & files::flags::ACCESS == files::flags::READ_ONLY;
        if let Source::Memory(memory, _) = &open.source
            && is_shared
        {
            if is_read_only && protection & WRITE != 0 {
                return Err(Errno::Access);
            }
            let arguments = [address, length, protection, options];
            return self.memory.show(memory, position, arguments);
        }
        // Chi può scrivere nel file si aspetta di vedere ciò che cambia. SQLite allora lo legge senza la memoria.
        if is_shared && (protection & WRITE != 0 || !is_read_only) {
            return Err(Errno::NoDevice);
        }
        if access.is_writable_code() {
            return Err(Errno::Access);
        }
        if !position.is_multiple_of(PAGE) {
            return Err(Errno::Invalid);
        }
        self.files.read_at(file, position, &mut [])?;
        if !access.write
            && access.read
            && let Some(fixed) = self.files.fixed(file)
        {
            let range = self.memory.choose(address, length, options)?;
            let start = range.start;
            self.memory.show_fixed(&fixed, position, range, access)?;
            return Ok(start);
        }
        let start = self
            .memory
            .map([address, length, WRITE | 1, options | ANONYMOUS, 0, 0])?;
        let result = self
            .memory
            .write(start, length)
            .and_then(|target| self.files.read_at(file, position, target));
        let result = match result {
            Ok(_) if access == READ_WRITE => return Ok(start),
            Ok(_) => self.memory.change(start, length, protection),
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            self.memory.unmap(start, length)?;
            return Err(error);
        }
        Ok(start)
    }

    fn control_device(&mut self, file: u64, command: u64, value: u64) -> Result<u64, Errno> {
        const AVAILABLE: u64 = 0x541b;
        const SET_NO_WAIT: u64 = 0x5421;
        const KEEP_ON_EXEC: u64 = 0x5450;
        const CLOSE_ON_EXEC: u64 = 0x5451;
        const TAKE_TERMINAL: u64 = 0x540e;
        // Linux usa solo 32 bit, e musl estende il segno.
        let command = u64::from(command as u32);
        let open = self.files.get(file)?;
        match command {
            AVAILABLE if matches!(open.source, Source::Socket(_)) => {
                let count = self
                    .files
                    .with_socket(file, 0, |socket, network, changed| {
                        socket.available(network, changed)
                    })?;
                let target = self.memory.write(value, 4)?;
                target.copy_from_slice(&(count as u32).to_le_bytes());
                Ok(0)
            }
            AVAILABLE if let Source::Link(link) = &open.source => {
                let target = self.memory.write(value, 4)?;
                target.copy_from_slice(&(link.available() as u32).to_le_bytes());
                Ok(0)
            }
            AVAILABLE if let Source::Watcher(watcher) = &open.source => {
                let target = self.memory.write(value, 4)?;
                target.copy_from_slice(&(watcher.available() as u32).to_le_bytes());
                Ok(0)
            }
            SET_NO_WAIT => {
                let is_set = self.memory.read(value, 4)?.iter().any(|byte| *byte != 0);
                open.set_flags(if is_set { flags::NO_WAIT } else { 0 });
                Ok(0)
            }
            KEEP_ON_EXEC | CLOSE_ON_EXEC => {
                let closes = command == CLOSE_ON_EXEC;
                self.files.set_closes_on_exec(file, closes).map(|()| 0)
            }
            _ => match &open.source {
                Source::Terminal(_) if command == TAKE_TERMINAL => self.take_terminal(&open),
                Source::Terminal(terminal) => self.control_terminal(terminal, command, value),
                Source::Console(master) => self.control_console(master, command, value),
                Source::Sound(sound) => {
                    // Le richieste con un numero lo indicano nei due bit più alti.
                    const HAS_NUMBER: u64 = 1 << 30;
                    let mut number = [0; 4];
                    if command & HAS_NUMBER != 0 {
                        number.copy_from_slice(self.memory.read(value, 4)?);
                    }
                    let answer = sound.control(command, i32::from_le_bytes(number))?;
                    let target = self.memory.write(value, answer.len() as u64 * 4)?;
                    for (target, number) in target.as_chunks_mut().0.iter_mut().zip(answer) {
                        *target = number.to_le_bytes();
                    }
                    Ok(0)
                }
                Source::Pcm(pcm) if matches!(command, pcm::WRITE_FRAMES | pcm::READ_FRAMES) => {
                    let size = pcm.frame_size();
                    let writes = command == pcm::WRITE_FRAMES;
                    self.move_frames(file, value, size, writes)
                }
                Source::Pcm(_) | Source::SoundCard => {
                    /// Il programma si aspetta una risposta nello stesso posto.
                    const ANSWERS: u64 = 1 << 31;
                    // Le richieste contengono la lunghezza dell'argomento.
                    let length = command >> 16 & 0x3fff;
                    let mut data = self.memory.read(value, length)?.to_vec();
                    match &open.source {
                        Source::Pcm(pcm) => {
                            if command == pcm::SYNCHRONIZE {
                                self.move_parts(pcm, &data)?;
                            }
                            pcm.control(command, &mut data)?;
                        }
                        _ => pcm::control_card(command, &mut data)?,
                    }
                    if command & ANSWERS != 0 {
                        self.memory.write(value, length)?.copy_from_slice(&data);
                    }
                    Ok(0)
                }
                _ => Err(Errno::NotTerminal),
            },
        }
    }

    /// Trasferisce i campioni della memoria che su Linux il programma condivide con la scheda audio.
    fn move_parts(&mut self, pcm: &Pcm, data: &[u8]) -> Result<(), Errno> {
        while let Some((address, length)) = pcm.next_part(data)? {
            let has_moved = if pcm.records() {
                pcm.fill_part(self.memory.write(address, length)?)?
            } else {
                pcm.take_part(self.memory.read(address, length)?)?
            };
            if !has_moved {
                break;
            }
        }
        Ok(())
    }

    /// Trasferisce campioni con l'interfaccia ALSA: come una lettura o una scrittura, ma il risultato va nell'argomento.
    fn move_frames(
        &mut self,
        file: u64,
        argument: u64,
        size: u64,
        writes: bool,
    ) -> Result<u64, Errno> {
        let [_, address, count] = self.memory.read_words(argument)?;
        let length = count.checked_mul(size).ok_or(Errno::Invalid)?;
        let done = if writes {
            self.write_file(file, address, length, true)?
        } else {
            self.read_file(file, address, length, true)?
        };
        // Durante un'attesa la chiamata si ripete.
        if self.pause.is_none() {
            self.memory.write_words(argument, &[done / size])?;
        }
        Ok(0)
    }

    fn control(&mut self, file: u64, command: u64, value: u64) -> Result<u64, Errno> {
        const DUPLICATE: u64 = 0;
        const GET_DESCRIPTOR: u64 = 1;
        const SET_DESCRIPTOR: u64 = 2;
        const GET_FLAGS: u64 = 3;
        const SET_FLAGS: u64 = 4;
        const ASK_LOCK: u64 = 5;
        const SET_LOCK: u64 = 6;
        const WAIT_LOCK: u64 = 7;
        const ASK_FILE_LOCK: u64 = 36;
        const SET_FILE_LOCK: u64 = 37;
        const WAIT_FILE_LOCK: u64 = 38;
        const DUPLICATE_AND_CLOSE: u64 = 1030;
        const ADD_SEALS: u64 = 1033;
        let open = self.files.get(file)?;
        match command {
            DUPLICATE | DUPLICATE_AND_CLOSE => {
                let closes = command == DUPLICATE_AND_CLOSE;
                self.files.duplicate(file, value, closes)
            }
            GET_DESCRIPTOR => self.files.closes_on_exec(file).map(u64::from),
            SET_DESCRIPTOR => {
                let closes = value & 1 != 0;
                self.files.set_closes_on_exec(file, closes).map(|()| 0)
            }
            GET_FLAGS => Ok(open.flags()),
            // Il divieto vale per chi riceve il file: qui nessuno lo modifica.
            ADD_SEALS if matches!(open.source, Source::Memory(..)) => Ok(0),
            SET_FLAGS => {
                open.set_flags(value);
                Ok(0)
            }
            ASK_LOCK | SET_LOCK | WAIT_LOCK => {
                self.lock_part(file, command - ASK_LOCK, value, Scope::Client)
            }
            ASK_FILE_LOCK | SET_FILE_LOCK | WAIT_FILE_LOCK => {
                self.lock_part(file, command - ASK_FILE_LOCK, value, Scope::File)
            }
            _ => Err(Errno::Invalid),
        }
    }

    /// `action`: zero per sapere se il blocco è possibile, uno per averlo, due per attenderlo.
    fn lock_part(
        &mut self,
        file: u64,
        action: u64,
        address: u64,
        scope: Scope,
    ) -> Result<u64, Errno> {
        const FREE: u16 = 2;
        const LENGTH: u64 = 32;
        let [head, start, length, _] = self.memory.read_words(address)?;
        let [kind, base] = [head as u16, (head >> 16) as u16];
        let lock = match kind {
            0 => FileLock::Shared,
            1 => FileLock::Exclusive,
            FREE => FileLock::Free,
            _ => return Err(Errno::Invalid),
        };
        let base = match base {
            0 => 0,
            1 => self.files.seek(file, 0, 1)?,
            2 => self.files.describe(file)?.length,
            _ => return Err(Errno::Invalid),
        };
        let start = base.checked_add_signed(start.cast_signed());
        let start = start.ok_or(Errno::Invalid)?;
        let length = length.cast_signed();
        // Senza lunghezza arriva alla fine, comunque il file si allunghi; una negativa va all'indietro.
        let other = start.checked_add_signed(length).ok_or(Errno::Invalid)?;
        let range = match length {
            0 => start..u64::MAX,
            _ => start.min(other)..start.max(other),
        };
        let range = Bytes {
            start: range.start,
            end: range.end,
        };
        if action != 0 {
            let result = self.files.lock(file, lock, range, scope, false);
            return self.wait_for_lock(result, action == 2);
        }
        if lock == FileLock::Free {
            return Err(Errno::Invalid);
        }
        let is_free = match self.files.lock(file, lock, range, scope, true) {
            Ok(()) => true,
            Err(Errno::TryAgain) => false,
            Err(error) => return Err(error),
        };
        // Di chi lo occupa non si conosce il processo: su Linux capita con altri computer.
        let target = self.memory.write(address, LENGTH)?;
        if is_free {
            target[..2].copy_from_slice(&FREE.to_le_bytes());
        } else {
            target[..2].copy_from_slice(&1_u16.to_le_bytes());
            target[24..28].copy_from_slice(&(-1_i32).to_le_bytes());
        }
        Ok(0)
    }

    /// `flock`: appartiene al file aperto, non al processo.
    fn lock_whole(&mut self, file: u64, options: u64) -> Result<u64, Errno> {
        const NO_WAIT: u64 = 4;
        let lock = match options & !NO_WAIT {
            1 => FileLock::Shared,
            2 => FileLock::Exclusive,
            8 => FileLock::Free,
            _ => return Err(Errno::Invalid),
        };
        let result = (self.files).lock(file, lock, ALL_BYTES, Scope::File, false);
        self.wait_for_lock(result, options & NO_WAIT == 0)
    }

    /// Il servizio dei file non avvisa quando un blocco finisce: si riprova dopo poco.
    fn wait_for_lock(&mut self, result: Result<(), Errno>, waits: bool) -> Result<u64, Errno> {
        const PAUSE: Duration = Duration::from_millis(20);
        match result {
            Err(Errno::TryAgain) if waits => {
                let deadline = nova_rt::now().checked_add(PAUSE);
                self.pause = Some(Pause::new(Event::Nothing, deadline));
                Ok(0)
            }
            result => result.map(|()| 0),
        }
    }

    fn write_time(&mut self, address: u64, time: Duration) -> Result<u64, Errno> {
        let words = seconds_and_nanoseconds(time);
        self.memory.write_words(address, &words).map(|()| 0)
    }

    fn sleep(&mut self, id: u64, is_date: bool, address: u64) -> Result<u64, Errno> {
        let deadline = self.thread.progress.deadline(|| {
            let time = duration(self.memory.read_words(address)?)?;
            let now = clock(id)?;
            Ok(Some(if is_date {
                time.saturating_sub(now)
            } else {
                time
            }))
        })?;
        if !is_past(deadline) {
            self.pause = Some(Pause::new(Event::Nothing, deadline));
        }
        Ok(0)
    }

    /// La libreria C tiene in `fs` i dati di ogni thread.
    fn set_thread_data(&mut self, code: u64, address: u64) -> Result<u64, Errno> {
        if code != SET_FS {
            return Err(Errno::Invalid);
        }
        // Il programma può usarlo solo dentro la propria memoria.
        self.memory.read(address, 8)?;
        let pointer = ptr::with_exposed_provenance_mut(address as usize);
        // SAFETY: `fs` appartiene al programma: qui non si usano dati per thread.
        unsafe { thread::set_pointer(pointer) }.map_err(|_| Errno::Fault)?;
        self.thread.data = address;
        Ok(0)
    }

    /// Fuori dalle cartelle del programma non c'è un disco: lo spazio vale zero, come su Linux.
    fn describe_disk(&mut self, path: &[u8], address: u64) -> Result<u64, Errno> {
        const LONGEST_NAME: u64 = 255;
        /// `NOVA`: nessun tipo di Linux ha questo numero.
        const KIND: u64 = 0x4e4f_5641;
        let mut words = [0; 15];
        words[0] = KIND;
        words[1] = PAGE;
        if let Some(space) = self.files.space(path)? {
            // Totale, libero e disponibile per il programma, in pagine.
            words[2] = space.total / PAGE;
            words[3] = space.free / PAGE;
            words[4] = words[3];
        }
        words[8] = LONGEST_NAME;
        words[9] = PAGE;
        self.memory.write_words(address, &words).map(|()| 0)
    }

    fn describe_system(&mut self, address: u64) -> Result<u64, Errno> {
        const FIELD: usize = 65;
        let target = self.memory.write(address, 6 * FIELD as u64)?;
        target.fill(0);
        // Nome, computer, versione, compilazione, processore e dominio.
        let fields = ["Linux", "nova", "6.1.0-nova", "NOVA OS", "x86_64", "(none)"];
        for (field, text) in target.as_chunks_mut::<FIELD>().0.iter_mut().zip(fields) {
            field[..text.len()].copy_from_slice(text.as_bytes());
        }
        Ok(0)
    }

    /// Tempo e memoria usati. Tutto il tempo risulta del programma: quello speso dal sistema non si distingue.
    fn write_usage(&mut self, who: u64, address: u64) -> Result<u64, Errno> {
        const ITSELF: i32 = 0;
        const CHILDREN: i32 = -1;
        const THREAD: i32 = 1;
        let mut words = [0; 18];
        match who as i32 {
            // Quello dei processi avviati non si conosce, e del solo thread nemmeno.
            CHILDREN | THREAD => {}
            ITSELF => {
                let usage = nova_rt::process::own_usage().map_err(|_| Errno::Io)?;
                let time = Duration::from_nanos(usage.processor);
                words[0] = time.as_secs();
                words[1] = time.subsec_micros().into();
                words[4] = usage.pages * PAGE / 1024;
            }
            _ => return Err(Errno::Invalid),
        }
        self.memory.write_words(address, &words).map(|()| 0)
    }

    /// Per il programma la memoria del computer è quella che può usare.
    fn describe_computer(&mut self, address: u64) -> Result<u64, Errno> {
        /// Più di ogni computer: vuol dire che non c'è un limite.
        const UNKNOWN_LIMIT: u64 = 1 << 50;
        const ASSUMED_FREE: u64 = 128 << 20;
        let usage = nova_rt::process::own_usage().map_err(|_| Errno::Io)?;
        let mut words = [0; 14];
        words[0] = nova_rt::now().as_secs();
        // Senza un limite proprio nessuno dice quanta memoria c'è: meglio una quantità prudente.
        let limit = match usage.limit.checked_mul(PAGE) {
            Some(limit) if limit < UNKNOWN_LIMIT => limit,
            _ => (usage.pages * PAGE).saturating_add(ASSUMED_FREE),
        };
        words[4] = limit;
        words[5] = limit.saturating_sub(usage.pages * PAGE);
        // Thread del computer, di cui il programma conosce solo i propri.
        words[10] = self.threads;
        // Byte di ogni unità delle quantità sopra.
        words[13] = 1;
        self.memory.write_words(address, &words).map(|()| 0)
    }
}

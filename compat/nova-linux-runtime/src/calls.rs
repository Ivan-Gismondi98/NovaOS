//! Chiamate del programma: arrivano qui dal kernel, che non le conosce, e diventano chiamate a NOVA OS.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::arch::{asm, naked_asm};
use core::cell::UnsafeCell;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use core::time::Duration;

use nova_linux_abi::{Access, Errno, FileRecord, PAGE, encode, name, number};
use nova_rt::ipc::wait;
use nova_rt::{CallError, log_format, placed, thread};

use crate::files::{Files, MAX_FILES, Saved, flags};
use crate::load::{self, Entry, Refusal, STACK};
use crate::memory::{ANONYMOUS, Memory, READ_WRITE, SHARING};
use crate::processes::{Processes, Status};

/// Utente e gruppo comunicati al programma. Non corrispondono a nulla in NOVA OS.
pub(crate) const USER: u64 = 1000;

const SIGNALS: usize = 64;
const PIPE_SIGNAL: u64 = 13;
const KILL: u64 = 9;
/// Azione che ignora un segnale.
const IGNORE: u64 = 1;
const NANOSECONDS: u64 = 1_000_000_000;
/// Il più lungo elenco di parti di `readv` e `writev`.
const MAX_PARTS: u64 = 1024;
/// Più di quelle di Linux. Le chiamate successive contano come una sola.
const NUMBERS: usize = 512;

/// Cartella corrente, al posto di un descrittore.
const HERE: u64 = -100_i64 as u64;
/// Il collegamento stesso, non la sua destinazione.
const NO_FOLLOW: u64 = 0x100;

const CALL_STACK: usize = 64 * 1024;

#[repr(align(16))]
struct Stack(UnsafeCell<[u8; CALL_STACK]>);

// SAFETY: lo usa solo `receive`, dall'unico thread, mai tramite riferimenti.
unsafe impl Sync for Stack {}

/// Separato da quello del programma, che può essere piccolo o esaurito.
static STACK_FOR_CALLS: Stack = Stack(UnsafeCell::new([0; CALL_STACK]));

/// Impostato una volta, prima che il programma inizi.
static LINUX: AtomicPtr<Linux> = AtomicPtr::new(ptr::null_mut());

/// Stato del programma.
pub(crate) struct Linux {
    memory: Memory,
    files: Files,
    /// Ciò che il programma ha chiesto per ogni segnale, a partire dal numero 1.
    actions: [[u64; 4]; SIGNALS],
    blocked: u64,
    /// Chiamate non supportate già segnalate nel registro.
    reported: [bool; NUMBERS + 1],
    processes: Processes,
    /// Processo sospeso da `vfork`, mentre il suo thread fa la parte di quello nuovo.
    original: Option<Box<Original>>,
    /// Il processo deve finire così appena la chiamata termina.
    ending: Option<Status>,
}

/// Stato da ripristinare quando il nuovo processo esegue un programma o finisce.
struct Original {
    registers: Registers,
    files: Saved,
    actions: [[u64; 4]; SIGNALS],
    blocked: u64,
    /// Numeri dell'originale e di chi lo ha avviato.
    number: u64,
    parent: u64,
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
    flags: u64,
    instruction: u64,
    stack: u64,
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
        "push r15",
        "push r14",
        "push r13",
        "push r12",
        "push rbp",
        "push rbx",
        "push r9",
        "push r8",
        "push r10",
        "push rdx",
        "push rsi",
        "push rdi",
        "push rax",
        "mov rdi, rsp",
        "call {answer}",
        "pop rax",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop r10",
        "pop r8",
        "pop r9",
        "pop rbx",
        "pop rbp",
        "pop r12",
        "pop r13",
        "pop r14",
        "pop r15",
        "popfq",
        "pop rcx",
        "pop rsp",
        "jmp rcx",
        answer = sym answer,
    )
}

/// # Safety
///
/// Solo da `receive`, con registri validi.
unsafe extern "C" fn answer(registers: *mut Registers) {
    // SAFETY: garantito da chi chiama.
    let registers = unsafe { &mut *registers };
    // SAFETY: `run` lo ha impostato e non lo usa più. Il programma ha un solo thread e una chiamata finisce
    // prima della successiva.
    let linux = unsafe { &mut *LINUX.load(Ordering::Relaxed) };
    linux.serve(registers);
}

/// Il primo ingresso nel programma, con i registri azzerati come su Linux.
///
/// # Safety
///
/// Gli indirizzi devono essere quelli di un programma caricato.
unsafe fn enter(entry: Entry) -> ! {
    // SAFETY: garantito da chi chiama. Da qui il thread esegue solo il programma e `receive`.
    unsafe {
        asm!(
            "mov rsp, {stack}",
            "push {address}",
            "xor eax, eax",
            "xor ebx, ebx",
            "xor ecx, ecx",
            "xor edx, edx",
            "xor esi, esi",
            "xor edi, edi",
            "xor ebp, ebp",
            "xor r8d, r8d",
            "xor r9d, r9d",
            "xor r10d, r10d",
            "xor r11d, r11d",
            "xor r12d, r12d",
            "xor r13d, r13d",
            "xor r14d, r14d",
            "xor r15d, r15d",
            "cld",
            "ret",
            stack = in(reg) entry.stack,
            address = in(reg) entry.address,
            options(noreturn),
        )
    }
}

fn seconds_and_nanoseconds(time: Duration) -> [u64; 2] {
    [time.as_secs(), u64::from(time.subsec_nanos())]
}

fn duration([seconds, nanoseconds]: [u64; 2]) -> Result<Duration, Errno> {
    if seconds > i64::MAX as u64 || nanoseconds >= NANOSECONDS {
        return Err(Errno::Invalid);
    }
    Ok(Duration::new(seconds, nanoseconds as u32))
}

/// Ora dell'orologio indicato.
fn clock(id: u64) -> Result<Duration, Errno> {
    match id {
        // Data, anche nella versione meno precisa.
        0 | 5 => nova_rt::date().ok_or(Errno::Invalid),
        // Tempo dall'avvio, nelle varianti di Linux.
        1 | 4 | 6 | 7 => Ok(nova_rt::now()),
        _ => Err(Errno::Invalid),
    }
}

impl Linux {
    pub(crate) fn new(memory: Memory, files: Files, processes: Processes) -> Self {
        Self {
            memory,
            files,
            actions: [[0; 4]; SIGNALS],
            blocked: 0,
            reported: [false; NUMBERS + 1],
            processes,
            original: None,
            ending: None,
        }
    }

    /// Passa l'esecuzione al programma.
    pub(crate) fn run(self, entry: Entry) -> ! {
        LINUX.store(Box::into_raw(Box::new(self)), Ordering::Relaxed);
        let stack = STACK_FOR_CALLS.0.get().addr() + CALL_STACK;
        // SAFETY: `receive` rispetta le regole della chiamata e lo stack serve solo a lei.
        let result = unsafe { placed::redirect_calls(receive as *const () as usize, stack) };
        if let Err(error) = result {
            panic!("chiamate del programma non ricevute: {error:?}");
        }
        // SAFETY: `load` ha preparato il programma e il suo stack.
        unsafe { enter(entry) }
    }

    /// Esegue la chiamata e modifica i registri con cui il programma riprende.
    fn serve(&mut self, registers: &mut Registers) {
        match registers.value {
            number::CLONE => {
                /// La memoria resta in comune e l'originale attende: l'unico caso realizzabile così.
                const SHARED_AND_WAITING: u64 = 0x4100;
                /// Segnale alla fine, che qui non arriva comunque.
                const SIGNAL: u64 = 0xff;
                let [options, stack, ..] = registers.arguments;
                if options & !SIGNAL == SHARED_AND_WAITING {
                    self.split(registers, stack);
                } else {
                    registers.value = encode(Err(self.refuse(number::CLONE)));
                }
            }
            number::VFORK => self.split(registers, 0),
            number::EXECVE => {
                if let Err(error) = self.execute(registers) {
                    registers.value = encode(Err(error));
                }
            }
            call => registers.value = encode(self.answer(call, registers.arguments)),
        }
        if let Some(status) = self.ending.take() {
            self.end(status, registers);
        }
    }

    /// Da qui il thread fa la parte di un nuovo processo, che condivide la memoria ma non i file.
    fn split(&mut self, registers: &mut Registers, stack: u64) {
        // Un processo nuovo che ne crea un altro prima di eseguire un programma: nessuno ne ha bisogno.
        if self.original.is_some() {
            registers.value = encode(Err(self.refuse(number::VFORK)));
            return;
        }
        let new = match self.processes.reserve() {
            Ok(new) => new,
            Err(error) => {
                registers.value = encode(Err(error));
                return;
            }
        };
        self.original = Some(Box::new(Original {
            registers: *registers,
            files: self.files.save(),
            actions: self.actions,
            blocked: self.blocked,
            number: self.processes.number,
            parent: self.processes.parent,
        }));
        self.processes.parent = self.processes.number;
        self.processes.number = new;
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
        self.actions = original.actions;
        self.blocked = original.blocked;
        self.processes.number = original.number;
        self.processes.parent = original.parent;
    }

    fn end(&mut self, status: Status, registers: &mut Registers) {
        match self.original.take() {
            Some(original) => {
                self.processes.add_ended(self.processes.number, status);
                self.join(*original, registers);
            }
            None => nova_rt::exit(status.code()),
        }
    }

    fn execute(&mut self, registers: &mut Registers) -> Result<(), Errno> {
        let [path, arguments, variables, ..] = registers.arguments;
        let path = self.path(HERE, path)?;
        let arguments = self.texts(arguments)?;
        let variables = self.texts(variables)?;
        let image = load::examine(&mut self.files, path.clone(), arguments.clone());
        let image = image.map_err(|refusal| match refusal {
            Refusal::NotFound => Errno::NotFound,
            Refusal::Unreadable => Errno::Access,
            _ => Errno::NotProgram,
        })?;
        if let Some(original) = self.original.take() {
            image.close(&mut self.files)?;
            let new = self.processes.number;
            let files = &mut self.files;
            // Chi lo avvia è l'originale.
            self.processes.number = original.number;
            let result = self
                .processes
                .start(new, &path, &arguments, &variables, files);
            self.processes.number = new;
            if let Err(error) = result {
                self.original = Some(original);
                return Err(error);
            }
            self.join(*original, registers);
            return Ok(());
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
        // Le funzioni che ricevevano i segnali non esistono più.
        for action in &mut self.actions {
            if action[0] != IGNORE {
                *action = [0; 4];
            }
        }
        *registers = Registers {
            instruction: entry.address,
            stack: entry.stack,
            flags: registers.flags,
            ..Registers::default()
        };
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
        // Un numero negativo indica un gruppo, e tutti i processi appartengono allo stesso.
        let wanted = u64::try_from(wanted as i32)
            .ok()
            .filter(|wanted| *wanted != 0);
        let waits = options & DO_NOT_WAIT == 0;
        let Some((number, value)) = self.processes.wait(wanted, waits)? else {
            return Ok(0);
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

    fn answer(&mut self, call: u64, arguments: [u64; 6]) -> Result<u64, Errno> {
        let [first, second, third, fourth, fifth, _] = arguments;
        match call {
            number::READ => self.read(first, second, third),
            number::WRITE => self.write(first, second, third),
            number::READV => self.each_part(second, third, |linux, address, length| {
                linux.read(first, address, length)
            }),
            number::WRITEV => self.each_part(second, third, |linux, address, length| {
                linux.write(first, address, length)
            }),
            number::PREAD64 => {
                let target = self.memory.write(second, third)?;
                let count = self.files.read_at(first, fourth, target)?;
                Ok(count as u64)
            }
            number::PWRITE64 => {
                let source = self.memory.read(second, third)?;
                let count = self.files.write_at(first, fourth, source)?;
                Ok(count as u64)
            }
            number::LSEEK => self.files.seek(first, second.cast_signed(), third),
            number::CLOSE => self.files.close(first).map(|()| 0),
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
            number::FCHMOD => self.files.get(first).map(|_| 0),
            number::FCHMODAT => self.record(first, second, 0).map(|_| 0),
            number::UTIMENSAT if second == 0 => self.files.get(first).map(|_| 0),
            number::UTIMENSAT => self.record(first, second, fourth).map(|_| 0),
            number::UMASK => Ok(0o022),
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
            number::RENAME => self.rename(HERE, first, HERE, second),
            number::RENAMEAT => self.rename(first, second, third, fourth),
            // Le varianti, come lo scambio di due file, non esistono.
            number::RENAMEAT2 if fifth != 0 => Err(Errno::Invalid),
            number::RENAMEAT2 => self.rename(first, second, third, fourth),
            number::TRUNCATE => {
                let path = self.path(HERE, first)?;
                let file = self.files.open(path, flags::WRITE_ONLY)?;
                let result = self.files.set_length(file, second);
                self.files.close(file)?;
                result.map(|()| 0)
            }
            number::FTRUNCATE => self.files.set_length(first, second).map(|()| 0),
            number::FSYNC | number::FDATASYNC => self.files.sync(first).map(|()| 0),
            number::SYNC => self.files.sync_all().map(|()| 0),
            number::POLL => self.poll(first, second, third),
            number::IOCTL => self.control_device(first, second, third),
            number::FCNTL => self.control(first, second, third),

            number::MMAP if fourth & ANONYMOUS == 0 => self.map_file(arguments),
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
            number::GETPID | number::GETTID | number::SET_TID_ADDRESS => Ok(self.processes.number),
            number::GETPPID => Ok(self.processes.parent),
            // Senza terminali i gruppi di processi non servono: ognuno crede di guidare il proprio.
            number::SETSID | number::GETPGRP | number::GETPGID => Ok(self.processes.number),
            number::SETPGID => Ok(0),
            number::GETUID | number::GETGID | number::GETEUID | number::GETEGID => Ok(USER),
            number::ARCH_PRCTL => self.set_thread_data(first, second),
            // Riguarda la fine di un thread mentre altri attendono: qui ce n'è uno solo.
            number::SET_ROBUST_LIST => Ok(0),
            number::PRCTL => Self::control_process(first),
            number::SCHED_GETAFFINITY => {
                if second < 8 {
                    return Err(Errno::Invalid);
                }
                self.memory.write_words(third, &[1]).map(|()| 8)
            }
            number::UNAME => self.describe_system(first),
            number::GETRLIMIT => self.write_limit(first, second),
            number::PRLIMIT64 if third != 0 => Err(Errno::Access),
            number::PRLIMIT64 if fourth == 0 => Ok(0),
            number::PRLIMIT64 => self.write_limit(second, fourth),
            number::GETRANDOM => {
                let target = self.memory.write(first, second.min(1 << 20))?;
                nova_rt::random(target).map_err(|_| Errno::NoCall)?;
                Ok(target.len() as u64)
            }

            number::RT_SIGACTION => self.set_action(first, second, third),
            number::RT_SIGPROCMASK => self.block_signals(first, second, third),
            // Nessun segnale interrompe il programma: lo stack per riceverli non serve.
            number::SIGALTSTACK => {
                const DISABLED: u64 = 2;
                if second != 0 {
                    self.memory.write_words(second, &[0, DISABLED, 0])?;
                }
                Ok(0)
            }
            number::KILL | number::TKILL => self.signal(first, second),
            number::TGKILL if first == self.processes.number => self.signal(second, third),
            number::TGKILL => Err(Errno::Search),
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

    fn read(&mut self, file: u64, address: u64, length: u64) -> Result<u64, Errno> {
        self.files.get(file)?;
        let target = self.memory.write(address, length)?;
        self.files.read(file, target).map(|count| count as u64)
    }

    fn write(&mut self, file: u64, address: u64, length: u64) -> Result<u64, Errno> {
        self.files.get(file)?;
        let source = self.memory.read(address, length)?;
        let result = self.files.write(file, source);
        if result == Err(Errno::Pipe) {
            self.raise(PIPE_SIGNAL)?;
        }
        result.map(|count| count as u64)
    }

    /// Ripete l'operazione per ogni parte di un elenco, finché una non è incompleta.
    fn each_part(
        &mut self,
        list: u64,
        count: u64,
        mut operation: impl FnMut(&mut Self, u64, u64) -> Result<u64, Errno>,
    ) -> Result<u64, Errno> {
        if count > MAX_PARTS {
            return Err(Errno::Invalid);
        }
        let mut total = 0;
        for index in 0..count {
            let [address, length] = self.memory.read_words(list.wrapping_add(index * 16))?;
            if length == 0 {
                continue;
            }
            match operation(self, address, length) {
                Ok(done) => {
                    total += done;
                    if done < length {
                        break;
                    }
                }
                Err(_) if total > 0 => break,
                Err(error) => return Err(error),
            }
        }
        Ok(total)
    }

    /// Percorso assoluto dal testo del programma. `base` è la cartella da cui parte, se è relativo.
    fn path(&self, base: u64, address: u64) -> Result<Vec<u8>, Errno> {
        self.files.resolve(base, &self.memory.read_path(address)?)
    }

    fn open(&mut self, base: u64, address: u64, options: u64) -> Result<u64, Errno> {
        let path = self.path(base, address)?;
        self.files.open(path, options)
    }

    fn pipe(&mut self, address: u64, options: u64) -> Result<u64, Errno> {
        let [input, output] = self.files.pipe(options)?;
        let words = [input | output << 32];
        self.memory.write_words(address, &words).inspect_err(|_| {
            for file in [input, output] {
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

    fn create_directory(&mut self, base: u64, address: u64) -> Result<u64, Errno> {
        let path = self.path(base, address)?;
        self.files.create_directory(&path).map(|()| 0)
    }

    fn remove(&mut self, base: u64, address: u64, is_directory: bool) -> Result<u64, Errno> {
        let path = self.path(base, address)?;
        self.files.remove(&path, is_directory).map(|()| 0)
    }

    fn rename(&mut self, base: u64, from: u64, other: u64, to: u64) -> Result<u64, Errno> {
        let from = self.path(base, from)?;
        let to = self.path(other, to)?;
        self.files.rename(&from, &to).map(|()| 0)
    }

    /// Una copia del contenuto: le modifiche non arrivano al file, e quelle altrui non si vedono.
    fn map_file(&mut self, arguments: [u64; 6]) -> Result<u64, Errno> {
        const PRIVATE: u64 = 2;
        const WRITE: u64 = 2;
        let [address, length, protection, options, file, position] = arguments;
        let access = Access::from_protection(protection).ok_or(Errno::Invalid)?;
        let is_shared = options & SHARING != PRIVATE;
        if is_shared && protection & WRITE != 0 {
            return Err(Errno::NoDevice);
        }
        if access.is_writable_code() {
            return Err(Errno::Access);
        }
        if !position.is_multiple_of(PAGE) {
            return Err(Errno::Invalid);
        }
        self.files.read_at(file, position, &mut [])?;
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

    /// Attende che almeno un file sia pronto. `timeout` è in millisecondi, senza limite se negativo.
    fn poll(&mut self, list: u64, count: u64, timeout: u64) -> Result<u64, Errno> {
        if count > MAX_PARTS {
            return Err(Errno::Invalid);
        }
        let deadline = u64::try_from(timeout as i32)
            .ok()
            .map(|timeout| nova_rt::now() + Duration::from_millis(timeout));
        loop {
            let mut ready = 0;
            let mut pending = Vec::new();
            for entry in self.memory.write(list, count * 8)?.as_chunks_mut::<8>().0 {
                let [a, b, c, d, wanted @ .., _, _] = *entry;
                let mut answer = 0;
                // Un numero negativo si ignora.
                if let Ok(file) = u64::try_from(i32::from_le_bytes([a, b, c, d])) {
                    answer = self.files.readiness(file, u16::from_le_bytes(wanted));
                    if answer == 0 {
                        pending.push(self.files.get(file)?);
                    }
                }
                entry[6..].copy_from_slice(&answer.to_le_bytes());
                ready += u64::from(answer != 0);
            }
            let rest = deadline.map(|deadline| deadline.saturating_sub(nova_rt::now()));
            if ready > 0 || rest == Some(Duration::ZERO) {
                return Ok(ready);
            }
            let handles: Vec<_> = pending.iter().filter_map(|open| open.handle()).collect();
            let result = if handles.is_empty() {
                nova_rt::sleep(rest.unwrap_or(Duration::MAX)).map(|()| 0)
            } else {
                wait(&handles, rest)
            };
            match result {
                Ok(_) | Err(CallError::TimedOut) => {}
                Err(_) => return Err(Errno::Invalid),
            }
        }
    }

    fn control_device(&mut self, file: u64, command: u64, value: u64) -> Result<u64, Errno> {
        const SET_NO_WAIT: u64 = 0x5421;
        const KEEP_ON_EXEC: u64 = 0x5450;
        const CLOSE_ON_EXEC: u64 = 0x5451;
        let open = self.files.get(file)?;
        match command {
            SET_NO_WAIT => {
                let is_set = self.memory.read(value, 4)?.iter().any(|byte| *byte != 0);
                open.set_flags(if is_set { flags::NO_WAIT } else { 0 });
                Ok(0)
            }
            KEEP_ON_EXEC | CLOSE_ON_EXEC => {
                let closes = command == CLOSE_ON_EXEC;
                self.files.set_closes_on_exec(file, closes).map(|()| 0)
            }
            _ => Err(Errno::NotTerminal),
        }
    }

    fn control(&mut self, file: u64, command: u64, value: u64) -> Result<u64, Errno> {
        const DUPLICATE: u64 = 0;
        const GET_DESCRIPTOR: u64 = 1;
        const SET_DESCRIPTOR: u64 = 2;
        const GET_FLAGS: u64 = 3;
        const SET_FLAGS: u64 = 4;
        const DUPLICATE_AND_CLOSE: u64 = 1030;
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
            SET_FLAGS => {
                open.set_flags(value);
                Ok(0)
            }
            _ => Err(Errno::Invalid),
        }
    }

    fn write_time(&mut self, address: u64, time: Duration) -> Result<u64, Errno> {
        let words = seconds_and_nanoseconds(time);
        self.memory.write_words(address, &words).map(|()| 0)
    }

    fn sleep(&mut self, id: u64, is_date: bool, address: u64) -> Result<u64, Errno> {
        let time = duration(self.memory.read_words(address)?)?;
        let time = if is_date {
            time.saturating_sub(clock(id)?)
        } else {
            clock(id)?;
            time
        };
        nova_rt::sleep(time).map_err(|_| Errno::Invalid)?;
        Ok(0)
    }

    /// La libreria C tiene in `fs` i dati di ogni thread.
    fn set_thread_data(&mut self, code: u64, address: u64) -> Result<u64, Errno> {
        const SET_FS: u64 = 0x1002;
        if code != SET_FS {
            return Err(Errno::Invalid);
        }
        // Il programma può usarlo solo dentro la propria memoria.
        self.memory.read(address, 8)?;
        let pointer = ptr::with_exposed_provenance_mut(address as usize);
        // SAFETY: `fs` appartiene al programma: qui non si usano dati per thread.
        unsafe { thread::set_pointer(pointer) }.map_err(|_| Errno::Fault)?;
        Ok(0)
    }

    fn control_process(option: u64) -> Result<u64, Errno> {
        const SET_NAME: u64 = 15;
        const SET_AREA_NAME: u64 = 0x5356_4d41;
        match option {
            SET_NAME => Ok(0),
            // La libreria C ne fa a meno.
            SET_AREA_NAME => Err(Errno::Invalid),
            _ => Err(Errno::Invalid),
        }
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

    fn write_limit(&mut self, resource: u64, address: u64) -> Result<u64, Errno> {
        const STACK_SIZE: u64 = 3;
        const CORE_FILE: u64 = 4;
        const FILES: u64 = 7;
        let limit = match resource {
            STACK_SIZE => STACK,
            CORE_FILE => 0,
            FILES => MAX_FILES as u64,
            0..16 => u64::MAX,
            _ => return Err(Errno::Invalid),
        };
        self.memory
            .write_words(address, &[limit, limit])
            .map(|()| 0)
    }

    /// Conserva l'azione chiesta. Nessun segnale arriva dall'esterno: contano solo quelli che il programma
    /// invia a sé stesso.
    fn set_action(&mut self, signal: u64, new: u64, old: u64) -> Result<u64, Errno> {
        const STOP: u64 = 19;
        let index = signal.wrapping_sub(1) as usize;
        if index >= SIGNALS || new != 0 && [KILL, STOP].contains(&signal) {
            return Err(Errno::Invalid);
        }
        let action = match new {
            0 => self.actions[index],
            _ => self.memory.read_words(new)?,
        };
        if old != 0 {
            self.memory.write_words(old, &self.actions[index])?;
        }
        self.actions[index] = action;
        Ok(0)
    }

    fn block_signals(&mut self, how: u64, new: u64, old: u64) -> Result<u64, Errno> {
        let mut blocked = self.blocked;
        if new != 0 {
            let [set] = self.memory.read_words(new)?;
            blocked = match how {
                0 => blocked | set,
                1 => blocked & !set,
                2 => set,
                _ => return Err(Errno::Invalid),
            };
        }
        if old != 0 {
            self.memory.write_words(old, &[self.blocked])?;
        }
        self.blocked = blocked;
        Ok(0)
    }

    fn signal(&mut self, target: u64, signal: u64) -> Result<u64, Errno> {
        match signal {
            0..=64 if target != self.processes.number => {
                let result = self.processes.signal(target, signal as u8);
                result.map(|()| 0)
            }
            0 => Ok(0),
            1..=64 => self.raise(signal).map(|()| 0),
            _ => Err(Errno::Invalid),
        }
    }

    /// Un segnale inviato dal programma a sé stesso: lo ignora o lo termina. Le funzioni che li ricevono non
    /// sono ancora supportate.
    fn raise(&mut self, signal: u64) -> Result<(), Errno> {
        const DEFAULT: u64 = 0;
        // Figlio terminato, ripresa, dati urgenti e finestra ridimensionata.
        const HARMLESS: [u64; 4] = [17, 18, 23, 28];
        match self.actions[signal as usize - 1][0] {
            IGNORE => Ok(()),
            DEFAULT if HARMLESS.contains(&signal) => Ok(()),
            DEFAULT => {
                self.ending = Some(Status::Signal(signal as u8));
                Ok(())
            }
            _ => Err(self.refuse(number::KILL)),
        }
    }
}

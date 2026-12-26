//! Chiamate del programma: arrivano qui dal kernel, che non le conosce, e diventano chiamate a NOVA OS.

use alloc::boxed::Box;
use core::arch::{asm, naked_asm};
use core::cell::UnsafeCell;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use core::time::Duration;

use nova_linux_abi::{Errno, encode, name, number};
use nova_rt::{log_format, placed, thread};

use crate::load::{Entry, STACK};
use crate::memory::Memory;
use crate::streams::{Stream, Streams};

/// Utente e gruppo comunicati al programma. Non corrispondono a nulla in NOVA OS.
pub(crate) const USER: u64 = 1000;
/// Numero del processo e del suo unico thread. Il sistema non ne ha uno da mostrare.
const PROCESS: u64 = 100;

const SIGNALS: usize = 64;
const PIPE_SIGNAL: u64 = 13;
const NANOSECONDS: u64 = 1_000_000_000;
/// Il più lungo elenco di parti di `readv` e `writev`.
const MAX_PARTS: u64 = 1024;
/// Più di quelle di Linux. Le chiamate successive contano come una sola.
const NUMBERS: usize = 512;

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
    streams: Streams,
    /// Ciò che il programma ha chiesto per ogni segnale, a partire dal numero 1.
    actions: [[u64; 4]; SIGNALS],
    blocked: u64,
    /// Chiamate non supportate già segnalate nel registro.
    reported: [bool; NUMBERS + 1],
}

/// Registri del programma, nell'ordine in cui `receive` li salva.
#[repr(C)]
struct Registers {
    number: u64,
    arguments: [u64; 6],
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
        "push r9",
        "push r8",
        "push r10",
        "push rdx",
        "push rsi",
        "push rdi",
        "push rax",
        "mov rdi, rsp",
        "call {answer}",
        // Al posto di `rax`, che contiene il risultato.
        "pop rcx",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop r10",
        "pop r8",
        "pop r9",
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
unsafe extern "C" fn answer(registers: *const Registers) -> u64 {
    // SAFETY: garantito da chi chiama.
    let registers = unsafe { &*registers };
    // SAFETY: `run` lo ha impostato e non lo usa più. Il programma ha un solo thread e una chiamata finisce
    // prima della successiva.
    let linux = unsafe { &mut *LINUX.load(Ordering::Relaxed) };
    encode(linux.answer(registers.number, registers.arguments))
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
    pub(crate) fn new(memory: Memory, streams: Streams) -> Self {
        Self {
            memory,
            streams,
            actions: [[0; 4]; SIGNALS],
            blocked: 0,
            reported: [false; NUMBERS + 1],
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

    fn answer(&mut self, call: u64, arguments: [u64; 6]) -> Result<u64, Errno> {
        let [first, second, third, fourth, ..] = arguments;
        match call {
            number::READ => self.read(first, second, third),
            number::WRITE => self.write(first, second, third),
            number::READV => self.each_part(second, third, |linux, address, length| {
                linux.read(first, address, length)
            }),
            number::WRITEV => self.each_part(second, third, |linux, address, length| {
                linux.write(first, address, length)
            }),
            number::CLOSE => self.streams.close(first).map(|()| 0),
            number::FSTAT => self.describe(first, second),
            number::POLL => self.poll(first, second),
            number::IOCTL => self.streams.get(first).and(Err(Errno::NotTerminal)),
            number::FCNTL => self.control(first, second),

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

            number::EXIT | number::EXIT_GROUP => nova_rt::exit(first as u32 & 0xff),
            number::GETPID | number::GETTID | number::SET_TID_ADDRESS => Ok(PROCESS),
            number::GETPPID => Ok(1),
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
            number::TGKILL if first == PROCESS => self.signal(second, third),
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
        self.streams.get(file)?;
        let target = self.memory.write(address, length)?;
        self.streams.read(file, target).map(|count| count as u64)
    }

    fn write(&mut self, file: u64, address: u64, length: u64) -> Result<u64, Errno> {
        self.streams.get(file)?;
        let source = self.memory.read(address, length)?;
        let result = self.streams.write(file, source);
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

    /// I flussi si presentano come `pipe`, o come `/dev/null` se non sono collegati.
    fn describe(&mut self, file: u64, address: u64) -> Result<u64, Errno> {
        const PIPE: u64 = 0o010_600;
        const CHARACTERS: u64 = 0o020_666;
        let kind = match self.streams.get(file)? {
            Stream::Nothing => CHARACTERS,
            _ => PIPE,
        };
        // Dispositivo, numero, collegamenti, tipo con utente, gruppo, tipo di dispositivo, lunghezza,
        // blocco; poi numero di blocchi e date.
        let null_device = if kind == CHARACTERS { 0x103 } else { 0 };
        let mut words = [0; 18];
        words[1] = file + 1;
        words[2] = 1;
        words[3] = kind | USER << 32;
        words[4] = USER;
        words[5] = null_device;
        words[7] = PAGE_FOR_TRANSFERS;
        self.memory.write_words(address, &words).map(|()| 0)
    }

    /// Un flusso è sempre pronto: leggere o scrivere può comunque attendere.
    fn poll(&mut self, list: u64, count: u64) -> Result<u64, Errno> {
        const READY: u16 = 1 | 4;
        const WRONG: u16 = 0x20;
        if count > MAX_PARTS {
            return Err(Errno::Invalid);
        }
        let mut ready = 0;
        for entry in self.memory.write(list, count * 8)?.as_chunks_mut::<8>().0 {
            let [a, b, c, d, wanted @ .., _, _] = *entry;
            let file = i32::from_le_bytes([a, b, c, d]);
            let answer = match u64::try_from(file) {
                // Un numero negativo si ignora.
                Err(_) => 0,
                Ok(file) if self.streams.get(file).is_err() => WRONG,
                Ok(_) => u16::from_le_bytes(wanted) & READY,
            };
            entry[6..].copy_from_slice(&answer.to_le_bytes());
            ready += u64::from(answer != 0);
        }
        Ok(ready)
    }

    fn control(&self, file: u64, command: u64) -> Result<u64, Errno> {
        const GET_FLAGS: u64 = 1;
        const SET_FLAGS: u64 = 2;
        const GET_MODE: u64 = 3;
        let stream = self.streams.get(file)?;
        match command {
            GET_FLAGS | SET_FLAGS => Ok(0),
            // Sola lettura, sola scrittura o entrambe.
            GET_MODE => Ok(match stream {
                Stream::Reader(_) => 0,
                Stream::Writer(_) => 1,
                Stream::Nothing | Stream::Closed => 2,
            }),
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
            FILES => 1024,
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
        const KILL: u64 = 9;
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
        if target != PROCESS {
            return Err(Errno::Search);
        }
        match signal {
            0 => Ok(0),
            1..=64 => self.raise(signal).map(|()| 0),
            _ => Err(Errno::Invalid),
        }
    }

    /// Un segnale inviato dal programma a sé stesso: lo ignora o lo termina. Le funzioni che li ricevono non
    /// sono ancora supportate.
    fn raise(&mut self, signal: u64) -> Result<(), Errno> {
        const DEFAULT: u64 = 0;
        const IGNORE: u64 = 1;
        // Figlio terminato, ripresa, dati urgenti e finestra ridimensionata.
        const HARMLESS: [u64; 4] = [17, 18, 23, 28];
        match self.actions[signal as usize - 1][0] {
            IGNORE => Ok(()),
            DEFAULT if HARMLESS.contains(&signal) => Ok(()),
            // Come lo comunica una shell.
            DEFAULT => nova_rt::exit(128 + signal as u32),
            _ => Err(self.refuse(number::KILL)),
        }
    }
}

/// Dimensione consigliata per leggere e scrivere un flusso.
const PAGE_FOR_TRANSFERS: u64 = 4096;

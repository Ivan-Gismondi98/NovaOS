//! Segnali: funzioni che li ricevono, attese interrotte e invii tra thread e tra processi.

use std::arch::asm;
use std::cell::UnsafeCell;
use std::ffi::{c_int, c_long, c_uint, c_ulong, c_void};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{array, env, hint, mem, ptr, thread};

use crate::{INVALID, code, done};

const INTERRUPTED: i32 = 4;
const TRY_AGAIN: i32 = 11;

const USER_1: c_int = 10;
const USER_2: c_int = 12;
const ALARM: c_int = 14;
const TERMINATE: c_int = 15;
const CHILD: c_int = 17;

/// Opzioni di `sigaction`.
const WITH_INFORMATION: c_int = 4;
const ON_OWN_STACK: c_int = 0x0800_0000;
const RESTART: c_int = 0x1000_0000;

const BLOCK: c_int = 0;
const UNBLOCK: c_int = 1;

/// Uguale nelle due librerie C.
#[repr(C)]
struct Action {
    function: usize,
    mask: Set,
    options: c_int,
    back: usize,
}

type Set = [u64; 16];

/// Attesa che un segnale deve interrompere.
static FIVE_SECONDS: [c_long; 2] = [5, 0];

#[repr(C)]
pub(crate) struct Information {
    signal: c_int,
    pub(crate) error: c_int,
    pub(crate) code: c_int,
    unused: c_int,
    process: c_int,
    user: c_uint,
    status: c_int,
    rest: [c_int; 25],
}

#[repr(C)]
struct Stack {
    start: *mut c_void,
    options: c_int,
    size: usize,
}

unsafe extern "C" {
    fn _exit(code: c_int) -> !;
    fn sigaction(signal: c_int, new: *const Action, old: *mut Action) -> c_int;
    fn pthread_sigmask(how: c_int, new: *const Set, old: *mut Set) -> c_int;
    fn sigpending(set: *mut Set) -> c_int;
    fn sigsuspend(set: *const Set) -> c_int;
    fn sigtimedwait(
        set: *const Set,
        target: *mut Information,
        timeout: *const [c_long; 2],
    ) -> c_int;
    fn sigaltstack(new: *const Stack, old: *mut Stack) -> c_int;
    fn raise(signal: c_int) -> c_int;
    fn kill(process: c_int, signal: c_int) -> c_int;
    fn getppid() -> c_int;
    fn pause() -> c_int;
    fn alarm(seconds: c_uint) -> c_uint;
    fn setitimer(kind: c_int, new: *const [c_long; 4], old: *mut [c_long; 4]) -> c_int;
    fn nanosleep(time: *const [c_long; 2], rest: *mut [c_long; 2]) -> c_int;
    fn read(file: c_int, target: *mut c_void, length: usize) -> isize;
    fn pipe(files: *mut c_int) -> c_int;
    fn write(file: c_int, source: *const c_void, length: usize) -> isize;
    fn pthread_self() -> c_ulong;
    fn pthread_kill(thread: c_ulong, signal: c_int) -> c_int;
}

/// Ciò che le funzioni hanno visto.
static COUNT: AtomicUsize = AtomicUsize::new(0);
static SIGNAL: AtomicI32 = AtomicI32::new(0);
static SENDER: AtomicI32 = AtomicI32::new(0);
static STATUS: AtomicI32 = AtomicI32::new(0);
static ADDRESS: AtomicUsize = AtomicUsize::new(0);
static RESULT: AtomicU64 = AtomicU64::new(0);

#[cfg(target_arch = "x86_64")]
const WIDE_REGISTERS: &str = "Registri AVX";
#[cfg(target_arch = "aarch64")]
const WIDE_REGISTERS: &str = "Registri vettoriali e ordinari";

/// Come può fare una funzione che riceve un segnale.
#[cfg(target_arch = "x86_64")]
fn clear_wide_registers() {
    if is_x86_feature_detected!("avx") {
        // SAFETY: il processore ha l'istruzione. Una funzione può cambiare tutti questi registri.
        unsafe { asm!("vzeroall", clobber_abi("C")) };
    }
}

#[cfg(target_arch = "aarch64")]
fn clear_wide_registers() {
    // SAFETY: una funzione può cambiare tutti questi registri.
    unsafe {
        asm!(
            "movi v7.16b, #0",
            "movi v20.16b, #0",
            "mov x12, #0",
            "msr nzcv, xzr",
            clobber_abi("C")
        );
    }
}

extern "C" fn receive(signal: c_int, information: *const Information, context: *const c_void) {
    // SAFETY: chi ha chiamato la funzione le consegna informazioni valide.
    let information = unsafe { &*information };
    assert!(information.signal == signal && !context.is_null());
    // Usa i registri vettoriali, che chi è stato interrotto deve ritrovare.
    let numbers: [f64; 8] = array::from_fn(|index| hint::black_box(index as f64) * 1.5);
    RESULT.store(numbers.iter().sum::<f64>().to_bits(), Ordering::Relaxed);
    clear_wide_registers();
    SIGNAL.store(signal, Ordering::Relaxed);
    SENDER.store(information.process, Ordering::Relaxed);
    STATUS.store(information.status, Ordering::Relaxed);
    ADDRESS.store((&raw const numbers).addr(), Ordering::Relaxed);
    COUNT.fetch_add(1, Ordering::SeqCst);
}

extern "C" fn finish(_signal: c_int, _information: *const Information, _context: *const c_void) {
    // `std::process::exit` userebbe l'uscita del programma, che il segnale può avere interrotto.
    // SAFETY: termina il processo.
    unsafe { _exit(33) };
}

pub(crate) type Function = extern "C" fn(c_int, *const Information, *const c_void);

pub(crate) fn handle(signal: c_int, function: Function, options: c_int) -> io::Result<()> {
    let action = Action {
        function: function as usize,
        mask: [0; 16],
        options: options | WITH_INFORMATION,
        back: 0,
    };
    // SAFETY: le funzioni di queste prove usano solo valori atomici, o terminano il programma.
    done(unsafe { sigaction(signal, &raw const action, ptr::null_mut()) })
}

/// Zero per l'azione predefinita, uno per ignorarlo.
fn set_plain(signal: c_int, function: usize) -> io::Result<()> {
    let action = Action {
        function,
        mask: [0; 16],
        options: 0,
        back: 0,
    };
    // SAFETY: non è una funzione.
    done(unsafe { sigaction(signal, &raw const action, ptr::null_mut()) })
}

fn set(signals: &[c_int]) -> Set {
    let mut set = [0; 16];
    for signal in signals {
        set[0] |= 1 << (signal - 1);
    }
    set
}

fn change_mask(how: c_int, signals: &[c_int]) {
    let set = set(signals);
    // SAFETY: l'insieme è valido.
    let result = unsafe { pthread_sigmask(how, &raw const set, ptr::null_mut()) };
    assert_eq!(result, 0);
}

fn count() -> usize {
    COUNT.load(Ordering::SeqCst)
}

/// Un solo segnale ALARM dopo il tempo indicato.
fn start_timer(microseconds: c_long) -> io::Result<()> {
    let time = [0, 0, 0, microseconds];
    // SAFETY: l'indirizzo è valido.
    done(unsafe { setitimer(0, &raw const time, ptr::null_mut()) })
}

pub(crate) fn check() -> io::Result<()> {
    receive_own()?;
    interrupt_waits()?;
    use_threads()?;
    use_own_stack()?;
    use_processes()
}

fn receive_own() -> io::Result<()> {
    let own = std::process::id() as c_int;
    handle(USER_1, receive, 0)?;
    let before: [f64; 8] = array::from_fn(|index| hint::black_box(index as f64) + 0.25);
    // SAFETY: esegue `receive`.
    done(unsafe { raise(USER_1) })?;
    assert_eq!(before.iter().sum::<f64>(), 30.0);
    assert_eq!(f64::from_bits(RESULT.load(Ordering::Relaxed)), 42.0);
    assert_eq!((count(), SIGNAL.load(Ordering::Relaxed)), (1, USER_1));
    if keep_wide_registers(own) {
        COUNT.store(1, Ordering::SeqCst);
        println!("{WIDE_REGISTERS} conservati");
    }
    assert_eq!(SENDER.load(Ordering::Relaxed), own);

    // Uno bloccato attende, e due uguali contano come uno.
    change_mask(BLOCK, &[USER_1]);
    for _ in 0..2 {
        // SAFETY: come sopra.
        done(unsafe { kill(own, USER_1) })?;
    }
    let mut pending = [0; 16];
    // SAFETY: l'insieme è valido.
    done(unsafe { sigpending(&raw mut pending) })?;
    assert_eq!((count(), pending[0]), (1, set(&[USER_1])[0]));
    change_mask(UNBLOCK, &[USER_1]);
    assert_eq!(count(), 2);

    // Sblocca il segnale solo durante l'attesa.
    change_mask(BLOCK, &[USER_1]);
    // SAFETY: come sopra.
    unsafe { raise(USER_1) };
    let none = [0; 16];
    // SAFETY: l'insieme è valido.
    let result = code(done(unsafe { sigsuspend(&raw const none) }));
    assert_eq!((result, count()), (INTERRUPTED, 3));

    // Riceve senza eseguire la funzione.
    let wanted = set(&[USER_1]);
    let mut information = mem::MaybeUninit::<Information>::zeroed();
    let mut take = || {
        let timeout = [0, 20_000_000];
        // SAFETY: gli indirizzi sono validi.
        unsafe {
            sigtimedwait(
                &raw const wanted,
                information.as_mut_ptr(),
                &raw const timeout,
            )
        }
    };
    assert_eq!(take(), -1);
    assert_eq!(io::Error::last_os_error().raw_os_error(), Some(TRY_AGAIN));
    // SAFETY: come sopra.
    unsafe { raise(USER_1) };
    assert_eq!(take(), USER_1);
    change_mask(UNBLOCK, &[USER_1]);
    assert_eq!(count(), 3);

    set_plain(USER_1, 1)?;
    // SAFETY: il segnale è ignorato.
    done(unsafe { raise(USER_1) })?;
    assert_eq!(code(handle(9, receive, 0)), INVALID);
    Ok(())
}

/// La funzione del segnale azzera i registri AVX, che il programma ritrova comunque.
#[cfg(target_arch = "x86_64")]
fn keep_wide_registers(own: c_int) -> bool {
    let is_wide = is_x86_feature_detected!("avx");
    if is_wide {
        // SAFETY: il processore ha le istruzioni e il sistema ne permette l'uso.
        unsafe { keep_avx_registers(own) };
    }
    is_wide
}

/// Come sopra, con registri di ogni tipo: dopo una chiamata cambia solo quello del risultato, anche se nel frattempo
/// arriva un segnale.
#[cfg(target_arch = "aarch64")]
fn keep_wide_registers(own: c_int) -> bool {
    let [low, high, ordinary, flags]: [u64; 4];
    let (result, last): (i64, i64);
    // SAFETY: la chiamata `kill` (129) torna dopo aver eseguito `receive`, e cambia solo i registri indicati.
    unsafe {
        asm!(
            "fmov v7.2d, #1.5",
            "fmov v20.2d, #2.5",
            "mov x12, #1234",
            "cmp xzr, xzr",
            "svc #0",
            "mrs {flags}, nzcv",
            "umov {low}, v7.d[1]",
            "umov {high}, v20.d[1]",
            in("x8") 129_i64,
            inout("x0") i64::from(own) => result,
            inout("x1") i64::from(USER_1) => last,
            low = out(reg) low,
            high = out(reg) high,
            flags = out(reg) flags,
            out("x12") ordinary,
            out("v7") _,
            out("v20") _,
        );
    }
    assert_eq!((result, last), (0, USER_1.into()));
    assert_eq!([low, high].map(f64::from_bits), [1.5, 2.5]);
    assert_eq!((ordinary, flags), (1234, 0b0110 << 28));
    true
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx")]
fn keep_avx_registers(own: c_int) {
    use std::arch::x86_64::{_mm256_loadu_pd, _mm256_storeu_pd};

    let values = [1.5, 2.5, 3.5, 4.5];
    let mut found = [0.0; 4];
    // SAFETY: gli indirizzi sono validi. La chiamata `kill` (62) torna dopo aver eseguito `receive`, e cambia solo
    // i registri indicati.
    unsafe {
        let wide = _mm256_loadu_pd(values.as_ptr());
        let after;
        asm!(
            "syscall",
            inout("rax") 62_i64 => _,
            in("rdi") i64::from(own),
            in("rsi") i64::from(USER_1),
            out("rcx") _,
            out("r11") _,
            inout("ymm7") wide => after,
        );
        _mm256_storeu_pd(found.as_mut_ptr(), after);
    }
    assert_eq!(found, values);
}

fn interrupt_waits() -> io::Result<()> {
    let before = count();
    handle(ALARM, receive, 0)?;
    let start = Instant::now();
    start_timer(30_000)?;
    let mut rest = [0; 2];
    // SAFETY: gli indirizzi sono validi.
    let result = unsafe { nanosleep(&raw const FIVE_SECONDS, &raw mut rest) };
    assert_eq!(code(done(result)), INTERRUPTED);
    assert!(
        start.elapsed() < Duration::from_secs(4) && rest[0] == 4,
        "{rest:?}"
    );

    let mut files = [0; 2];
    // SAFETY: c'è posto per i due numeri.
    done(unsafe { pipe(files.as_mut_ptr()) })?;
    let read = || {
        let mut byte = 0_u8;
        // SAFETY: c'è posto per un byte.
        (unsafe { read(files[0], (&raw mut byte).cast(), 1) }, byte)
    };
    start_timer(30_000)?;
    assert_eq!(read().0, -1);
    assert_eq!(io::Error::last_os_error().raw_os_error(), Some(INTERRUPTED));

    // La stessa lettura ricomincia da sola.
    handle(ALARM, receive, RESTART)?;
    change_mask(BLOCK, &[ALARM]);
    let writer = thread::spawn(move || {
        while count() < before + 3 {
            thread::sleep(Duration::from_millis(5));
        }
        // SAFETY: legge un byte valido.
        assert_eq!(unsafe { write(files[1], b"x".as_ptr().cast(), 1) }, 1);
    });
    change_mask(UNBLOCK, &[ALARM]);
    start_timer(30_000)?;
    assert_eq!(read(), (1, b'x'));

    // Anche l'attesa della fine di un thread.
    writer.join().unwrap();
    change_mask(BLOCK, &[ALARM]);
    let sleeper = thread::spawn(|| thread::sleep(Duration::from_millis(300)));
    change_mask(UNBLOCK, &[ALARM]);
    start_timer(30_000)?;
    sleeper.join().unwrap();
    assert_eq!(count(), before + 4);

    // SAFETY: nessun effetto sulla memoria.
    assert_eq!(unsafe { (alarm(100), alarm(0), alarm(0)) }, (0, 100, 0));
    Ok(())
}

/// Un segnale per un solo thread, fermo in attesa.
fn use_threads() -> io::Result<()> {
    handle(USER_2, receive, 0)?;
    let before = count();
    let (sender, receiver) = mpsc::channel();
    let waiting = thread::spawn(move || {
        // SAFETY: indica questo thread.
        sender.send(unsafe { pthread_self() }).unwrap();
        // SAFETY: nessun effetto sulla memoria.
        assert_eq!(code(done(unsafe { pause() })), INTERRUPTED);
    });
    let target = receiver.recv().unwrap();
    while !waiting.is_finished() {
        thread::sleep(Duration::from_millis(20));
        let signal = if count() == before { USER_2 } else { 0 };
        // SAFETY: il thread esiste finché non lo attende `join`.
        let result = unsafe { pthread_kill(target, signal) };
        assert_eq!(result, 0);
    }
    waiting.join().unwrap();
    assert!(count() > before);
    Ok(())
}

struct Space(UnsafeCell<[u8; 32 * 1024]>);

// SAFETY: la usa solo il sistema, come stack di un thread.
unsafe impl Sync for Space {}

fn use_own_stack() -> io::Result<()> {
    static SPACE: Space = Space(UnsafeCell::new([0; 32 * 1024]));
    let new = Stack {
        start: SPACE.0.get().cast(),
        options: 0,
        size: 32 * 1024,
    };
    let mut old = mem::MaybeUninit::<Stack>::zeroed();
    // SAFETY: lo spazio resta valido per tutto il programma.
    done(unsafe { sigaltstack(&raw const new, old.as_mut_ptr()) })?;
    // SAFETY: il sistema l'ha scritto, e zero sarebbe comunque valido.
    let old = unsafe { old.assume_init() };
    for (options, is_inside) in [(ON_OWN_STACK, true), (0, false)] {
        handle(USER_2, receive, options)?;
        // SAFETY: esegue `receive`.
        done(unsafe { raise(USER_2) })?;
        let used = ADDRESS.load(Ordering::Relaxed);
        let offset = used.wrapping_sub(new.start.addr());
        assert_eq!(offset < new.size, is_inside);
    }
    // SAFETY: ripristina quello precedente, della libreria standard.
    done(unsafe { sigaltstack(&raw const old, ptr::null_mut()) })
}

fn start(kind: &str) -> io::Result<(Child, BufReader<std::process::ChildStdout>)> {
    let mut child = Command::new(env::current_exe()?)
        .args(["riceve", kind])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let output = child.stdout.take().map(BufReader::new);
    Ok((child, output.unwrap()))
}

fn use_processes() -> io::Result<()> {
    // La fine di un processo interrompe l'attesa.
    handle(CHILD, receive, 0)?;
    let before = count();
    let (mut child, _output) = start("esci")?;
    while count() == before {
        // SAFETY: gli indirizzi sono validi.
        unsafe { nanosleep(&raw const FIVE_SECONDS, ptr::null_mut()) };
    }
    assert_eq!(SIGNAL.load(Ordering::Relaxed), CHILD);
    assert_eq!(SENDER.load(Ordering::Relaxed), child.id() as c_int);
    assert_eq!(STATUS.load(Ordering::Relaxed), 21);
    assert_eq!(child.wait()?.code(), Some(21));
    set_plain(CHILD, 0)?;

    // Chi ha una funzione la esegue, chi non ce l'ha finisce anche se non chiama mai il sistema.
    for (kind, code, signal) in [
        ("attendi", Some(33), None),
        ("calcola", None, Some(TERMINATE)),
        ("ignora", Some(5), None),
    ] {
        let (mut child, mut output) = start(kind)?;
        let mut line = String::new();
        output.read_line(&mut line)?;
        assert_eq!(line, "pronto\n");
        // SAFETY: il processo esiste finché non lo attende `wait`.
        done(unsafe { kill(child.id() as c_int, TERMINATE) })?;
        let status = child.wait()?;
        assert_eq!((status.code(), status.signal()), (code, signal), "{kind}");
        output.read_to_string(&mut line)?;
    }

    // Un processo può avvisare chi lo ha avviato, che lo riceve mentre attende, anche se intanto è già finito.
    handle(USER_2, receive, RESTART)?;
    for _ in 0..10 {
        let before = count();
        let (mut child, _output) = start("avvisa")?;
        assert_eq!(child.wait()?.code(), Some(0));
        assert_eq!(count(), before + 1);
        assert_eq!(SENDER.load(Ordering::Relaxed), child.id() as c_int);
    }
    Ok(())
}

/// La parte del processo avviato.
pub(crate) fn act(arguments: &[String]) -> io::Result<ExitCode> {
    let ready = || -> io::Result<()> {
        println!("pronto");
        io::stdout().flush()
    };
    match arguments.first().map(String::as_str) {
        Some("esci") => return Ok(ExitCode::from(21)),
        Some("attendi") => {
            handle(TERMINATE, finish, 0)?;
            ready()?;
            loop {
                // SAFETY: nessun effetto sulla memoria.
                unsafe { pause() };
            }
        }
        Some("calcola") => {
            ready()?;
            loop {
                hint::spin_loop();
            }
        }
        Some("ignora") => {
            // `USER_1` era ignorato da chi ha avviato questo programma, e lo è ancora.
            // SAFETY: il segnale è ignorato.
            done(unsafe { raise(USER_1) })?;
            set_plain(TERMINATE, 1)?;
            ready()?;
            thread::sleep(Duration::from_millis(100));
            return Ok(ExitCode::from(5));
        }
        // SAFETY: chi ha avviato questo programma ha una funzione per il segnale.
        Some("avvisa") => done(unsafe { kill(getppid(), USER_2) })?,
        _ => return Ok(ExitCode::FAILURE),
    }
    Ok(ExitCode::SUCCESS)
}

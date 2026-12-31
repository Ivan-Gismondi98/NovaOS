//! Programma ordinario per Linux. Le prove di `tools/nova-dev` lo eseguono su NOVA OS, dove non sa di
//! trovarsi, collegato in modo statico con la libreria C `musl`.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

mod confined;
mod console;
mod drawing;
mod files;
mod locks;
mod network;
mod news;
mod processes;
mod pulse;
mod shared;
mod signals;
mod sound;
mod threads;
mod window;

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_long, c_uint, c_void};
use std::fs::File;
use std::io::{self, IsTerminal, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::os::fd::{AsRawFd, FromRawFd};
use std::process::{ExitCode, abort};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, hint, panic, ptr, slice, thread};

const PAGE: usize = 4096;

/// Errori di Linux.
const BAD_FILE: i32 = 9;
const NO_MEMORY: i32 = 12;
const ACCESS: i32 = 13;
const FAULT: i32 = 14;
const EXISTS: i32 = 17;
const INVALID: i32 = 22;
const NO_CALL: i32 = 38;

const READ: c_int = 1;
const WRITE: c_int = 2;
const EXECUTE: c_int = 4;
/// Memoria privata senza file.
const ANONYMOUS: c_int = 0x22;
const FIXED_NO_REPLACE: c_int = 0x10_0000;
const MAY_MOVE: c_int = 1;
const DISCARD: c_int = 4;

unsafe extern "C" {
    fn syscall(number: c_long, ...) -> c_long;
    fn mmap(
        address: *mut c_void,
        length: usize,
        protection: c_int,
        flags: c_int,
        file: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(address: *mut c_void, length: usize) -> c_int;
    fn mprotect(address: *mut c_void, length: usize, protection: c_int) -> c_int;
    fn mremap(address: *mut c_void, old: usize, new: usize, flags: c_int, ...) -> *mut c_void;
    fn getrusage(who: c_int, usage: *mut u64) -> c_int;
    fn sysinfo(computer: *mut u64) -> c_int;
    fn madvise(address: *mut c_void, length: usize, advice: c_int) -> c_int;
    fn mincore(address: *mut c_void, length: usize, present: *mut u8) -> c_int;
    fn setpriority(which: c_int, who: c_uint, priority: c_int) -> c_int;
    fn memfd_create(name: *const c_char, options: c_uint) -> c_int;
}

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().collect();
    match arguments.get(1).map(String::as_str) {
        Some("tutto") => {
            check_environment(&arguments);
            check_library();
            check_time();
            check_computer();
            check_memory();
            files::check().unwrap();
            processes::check().unwrap();
            console::check().unwrap();
            shared::check().unwrap();
            confined::check().unwrap();
            news::check().unwrap();
            locks::check().unwrap();
            check_errors();
            println!("Programma Linux provato");
            ExitCode::SUCCESS
        }
        // Solo per provarlo da sé.
        Some("terminale") => {
            console::check().unwrap();
            ExitCode::SUCCESS
        }
        Some("comune") => match arguments.get(2) {
            Some(file) => shared::act(file).unwrap(),
            None => {
                shared::check().unwrap();
                ExitCode::SUCCESS
            }
        },
        Some("recinto") => {
            confined::check().unwrap();
            ExitCode::SUCCESS
        }
        Some("notizie") => {
            news::check().unwrap();
            ExitCode::SUCCESS
        }
        Some("figlio") => processes::act(&arguments[2..]).unwrap(),
        Some("thread") => {
            threads::check().unwrap();
            files::leave_mark().unwrap();
            // Il programma finisce anche se un thread è ancora attivo.
            thread::spawn(|| thread::sleep(Duration::from_secs(600)));
            ExitCode::from(9)
        }
        Some("segnali") => {
            signals::check().unwrap();
            println!("Segnali provati");
            files::leave_mark().unwrap();
            ExitCode::SUCCESS
        }
        Some("pulse") => {
            pulse::check().unwrap();
            ExitCode::SUCCESS
        }
        Some("pulse-microfono") => {
            pulse::record().unwrap();
            ExitCode::SUCCESS
        }
        Some("suono") => {
            sound::check().unwrap();
            ExitCode::SUCCESS
        }
        Some("finestre") => {
            window::run().unwrap();
            ExitCode::SUCCESS
        }
        Some("rete") => {
            network::check(arguments.get(2).map(String::as_str)).unwrap();
            files::leave_mark().unwrap();
            ExitCode::SUCCESS
        }
        Some("rete-negata") => {
            network::check_denied();
            ExitCode::SUCCESS
        }
        Some("chiede") => network::act(&arguments[2]).unwrap(),
        Some("riceve") => signals::act(&arguments[2..]).unwrap(),
        Some("codice") => ExitCode::from(7),
        Some("interrompi") => abort(),
        Some("accesso") => {
            // SAFETY: l'accesso è vietato: il processo termina qui, come si aspetta la prova.
            let value = unsafe { ptr::without_provenance::<u8>(8).read_volatile() };
            println!("Letto ciò che non esiste: {value}");
            ExitCode::SUCCESS
        }
        Some("stack") => {
            println!("Stack senza fine: {}", use_stack(0));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("prova sconosciuta");
            ExitCode::FAILURE
        }
    }
}

fn use_stack(depth: u64) -> u64 {
    let space = hint::black_box([depth; 64]);
    if hint::black_box(true) {
        use_stack(depth + 1) + space[0]
    } else {
        depth
    }
}

fn check_environment(arguments: &[String]) {
    assert_eq!(arguments[2..], ["due parole", "", "però"]);
    assert_eq!(env::var("LINGUA").as_deref(), Ok("italiano"));
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    assert!(input.is_empty() && !io::stdout().is_terminal());
    println!("Argomenti e variabili ricevuti");
}

fn check_library() {
    // Le tabelle usano numeri casuali, le stampe i registri vettoriali.
    let squares: HashMap<u32, f64> = (0..5000).map(|n| (n, f64::from(n).powi(2))).collect();
    let total: f64 = squares.values().sum();
    assert_eq!(format!("{:.3}", total / 7.0), "5950595357.143");
    let mut words: Vec<String> = (0..20_000)
        .map(|n| format!("{:05}", n * 7919 % 20_000))
        .collect();
    words.sort();
    assert_eq!(
        (words[0].as_str(), words[19_999].as_str()),
        ("00000", "19999")
    );

    panic::set_hook(Box::new(|_| {}));
    let result = panic::catch_unwind(|| panic!("prova"));
    drop(panic::take_hook());
    assert!(result.is_err());
    println!("Libreria standard di Linux utilizzabile");
}

/// Il tempo di processore avanza mentre si lavora.
fn check_processor_time() {
    #[repr(C)]
    struct Time {
        seconds: i64,
        nanoseconds: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: c_int, time: *mut Time) -> c_int;
    }
    for clock in [2, 3] {
        let read = || {
            let mut time = Time {
                seconds: 0,
                nanoseconds: 0,
            };
            // SAFETY: scrive solo in `time`.
            assert_eq!(unsafe { clock_gettime(clock, &raw mut time) }, 0);
            (time.seconds, time.nanoseconds)
        };
        let start = read();
        while read() <= start {}
    }
}

fn check_time() {
    let start = Instant::now();
    check_processor_time();
    thread::sleep(Duration::from_millis(30));
    let passed = start.elapsed();
    assert!((30..5000).contains(&passed.as_millis()), "{passed:?}");
    // Dopo il 2025.
    let date = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    assert!(date.as_secs() > 1_750_000_000, "{date:?}");
    println!("Tempo e attese provati");
}

/// Ciò che il programma sa del computer e di sé.
fn check_computer() {
    let processors = thread::available_parallelism().unwrap().get();
    assert!(processors > 1, "{processors}");
    let mut computer = [0_u64; 14];
    // SAFETY: c'è posto per tutta la risposta.
    done(unsafe { sysinfo(computer.as_mut_ptr()) }).unwrap();
    let [total, free] = [computer[4], computer[5]];
    assert!(
        computer[13] == 1 && free > 0 && free < total,
        "{computer:?}"
    );
    let mut usage = [0_u64; 18];
    // SAFETY: come sopra.
    done(unsafe { getrusage(0, usage.as_mut_ptr()) }).unwrap();
    assert!(usage[0] + usage[1] > 0 && usage[4] > 0, "{usage:?}");
    println!("Computer descritto: {processors} processori");
}

/// Memoria ottenuta dal sistema.
struct Pages(*mut c_void, usize);

impl Pages {
    fn new(length: usize, protection: c_int) -> io::Result<Self> {
        Self::at(ptr::null_mut(), length, protection, ANONYMOUS)
    }

    fn at(
        address: *mut c_void,
        length: usize,
        protection: c_int,
        flags: c_int,
    ) -> io::Result<Self> {
        Self::map(address, length, protection, flags, -1, 0)
    }

    fn map(
        address: *mut c_void,
        length: usize,
        protection: c_int,
        flags: c_int,
        file: c_int,
        position: usize,
    ) -> io::Result<Self> {
        // SAFETY: nessuna prova chiede di sostituire memoria già in uso.
        let start = unsafe { mmap(address, length, protection, flags, file, position as i64) };
        if start.addr() == usize::MAX {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(start, length))
    }

    fn protect(&self, range: Range<usize>, protection: c_int) -> io::Result<()> {
        // SAFETY: riguarda solo questa memoria, senza riferimenti attivi.
        done(unsafe { mprotect(self.0.byte_add(range.start), range.len(), protection) })
    }

    /// Richiede i permessi di lettura e scrittura.
    fn content(&mut self) -> &mut [u8] {
        // SAFETY: la memoria esiste, ha un contenuto e appartiene a questo valore.
        unsafe { slice::from_raw_parts_mut(self.0.cast(), self.1) }
    }

    fn resize(&mut self, length: usize, flags: c_int) -> io::Result<()> {
        // SAFETY: nessun riferimento è attivo e il nuovo indirizzo sostituisce il precedente.
        let start = unsafe { mremap(self.0, self.1, length, flags) };
        if start.addr() == usize::MAX {
            return Err(io::Error::last_os_error());
        }
        (self.0, self.1) = (start, length);
        Ok(())
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        // SAFETY: nessuno la usa più.
        done(unsafe { munmap(self.0, self.1) }).unwrap();
    }
}

/// Il numero di una chiamata, che dipende dal processore.
const fn by_machine(x86_64: c_long, arm64: c_long) -> c_long {
    if cfg!(target_arch = "aarch64") {
        arm64
    } else {
        x86_64
    }
}

fn done(result: c_int) -> io::Result<()> {
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn code<T>(result: io::Result<T>) -> i32 {
    match result {
        Ok(_) => 0,
        Err(error) => error.raw_os_error().unwrap_or(-1),
    }
}

fn check_memory() {
    let mut pages = Pages::new(8 * PAGE, READ | WRITE).unwrap();
    pages.content().fill(5);
    // Permessi diversi per parti della stessa memoria, che resta intatta.
    pages.protect(PAGE..3 * PAGE, 0).unwrap();
    pages.protect(2 * PAGE..4 * PAGE, READ).unwrap();
    pages.protect(0..8 * PAGE, READ | WRITE).unwrap();
    assert!(pages.content().iter().all(|byte| *byte == 5));

    // SAFETY: la parte resta valida, ma torna azzerata.
    done(unsafe { madvise(pages.0.byte_add(PAGE), PAGE, DISCARD) }).unwrap();
    assert_eq!(pages.content()[PAGE - 1..=PAGE], [5, 0]);
    assert_eq!(pages.content()[2 * PAGE - 1..=2 * PAGE], [0, 5]);

    let mut present = [0; 8];
    // SAFETY: l'elenco ha un posto per ogni pagina, e il sistema scrive solo lì.
    done(unsafe { mincore(pages.0, 8 * PAGE, present.as_mut_ptr()) }).unwrap();
    assert_eq!(present.map(|byte| byte & 1), [1; 8]);
    let outside = ptr::without_provenance_mut(16 * PAGE);
    // SAFETY: come sopra. Quella memoria non esiste.
    let result = done(unsafe { mincore(outside, PAGE, present.as_mut_ptr()) });
    assert_eq!(code(result), NO_MEMORY);
    // SAFETY: la chiamata non usa la memoria del programma.
    done(unsafe { setpriority(0, 0, 5) }).unwrap();

    let next = pages.0.wrapping_byte_add(8 * PAGE);
    let blocker = Pages::at(next, PAGE, READ, ANONYMOUS | FIXED_NO_REPLACE);
    assert_eq!(code(pages.resize(16 * PAGE, 0)), NO_MEMORY);
    pages.resize(16 * PAGE, MAY_MOVE).unwrap();
    let content = pages.content();
    assert_eq!((content[0], content[PAGE], content[8 * PAGE]), (5, 0, 0));
    pages.resize(PAGE, 0).unwrap();
    pages.resize(4 * PAGE, 0).unwrap();
    assert_eq!(pages.content()[PAGE - 1..=PAGE], [5, 0]);
    drop(blocker);

    let taken = Pages::at(pages.0, PAGE, READ, ANONYMOUS | FIXED_NO_REPLACE);
    assert_eq!(code(taken), EXISTS);
    // Lo spazio senza permessi non occupa memoria: qui ce n'è più di quella concessa al programma.
    let mut reserved = Pages::new(1 << 30, 0).unwrap();
    reserved.protect(0..PAGE, READ | WRITE).unwrap();
    reserved.1 = PAGE;
    reserved.content()[7] = 1;
    reserved.1 = 1 << 30;
    drop(reserved);
    assert_eq!(code(Pages::new(1 << 30, READ | WRITE)), NO_MEMORY);
    assert_eq!(code(Pages::new(PAGE, WRITE | EXECUTE)), ACCESS);
    assert_eq!(code(pages.protect(0..PAGE, WRITE | EXECUTE)), ACCESS);
    assert_eq!(code(Pages::new(0, READ)), INVALID);
    check_shared_memory().unwrap();
    check_growing_memory().unwrap();
    println!("Memoria provata");
}

/// Un file senza nome conserva il proprio contenuto anche quando non lo si vede.
fn check_shared_memory() -> io::Result<()> {
    const SHARED: c_int = 1;
    const FIXED: c_int = 0x10;
    /// Più della metà della memoria concessa: una copia non ci starebbe. Si usano solo tre pagine.
    const LENGTH: usize = 16 << 20;
    // SAFETY: il nome termina con uno zero.
    let file = unsafe { memfd_create(c"prova".as_ptr(), 0) };
    done(file.min(0))?;
    // SAFETY: il file è appena stato creato, e non è di nessun altro.
    let mut file = unsafe { File::from_raw_fd(file) };
    file.set_len(LENGTH as u64)?;
    let show = |file: &File| {
        let null = ptr::null_mut();
        Pages::map(null, LENGTH, READ | WRITE, SHARED, file.as_raw_fd(), 0)
    };
    // Chromium consegna così agli altri processi una memoria che leggono soltanto.
    let reader = File::open(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
    let mut pages = show(&file)?;
    pages.content()[..3].copy_from_slice(b"uno");
    assert!(show(&reader).is_err() && (&reader).write(b"no").is_err());
    let place = reader.as_raw_fd();
    let mut seen = Pages::map(ptr::null_mut(), PAGE, READ, SHARED, place, 0)?;
    assert_eq!(&seen.content()[..3], b"uno");
    drop((seen, reader));
    pages.content()[LENGTH - 1] = 9;
    pages.protect(0..PAGE, 0)?;
    drop(pages);

    // Scrivere nel file mentre non lo si vede, e rivederlo.
    file.set_len(2 * PAGE as u64)?;
    file.write_all(b"due")?;
    let mut pages = Pages::map(
        ptr::null_mut(),
        2 * PAGE,
        READ | WRITE,
        SHARED,
        file.as_raw_fd(),
        0,
    )?;
    assert_eq!(&pages.content()[..4], b"due\0");
    pages.content()[PAGE] = 7;
    let place = pages.0;
    drop(pages);
    // Lo stesso posto per altra memoria: il file non deve cambiare.
    let mut other = Pages::at(place, 2 * PAGE, READ | WRITE, ANONYMOUS | FIXED)?;
    assert_eq!((other.0, other.content()[PAGE]), (place, 0));
    other.content().fill(1);
    file.seek(SeekFrom::Start(0))?;
    let mut content = Vec::new();
    file.read_to_end(&mut content)?;
    assert_eq!((content.len(), &content[..4]), (2 * PAGE, &b"due\0"[..]));
    assert_eq!((content[PAGE - 1], content[PAGE]), (0, 7));
    // Chiuso prima il file, poi tolta la memoria.
    file.set_len(LENGTH as u64)?;
    let mut pages = show(&file)?;
    // Ciò che si toglie dalla fine torna a zero.
    pages.content()[PAGE + 1] = 8;
    pages.content()[3 * PAGE] = 8;
    file.set_len(PAGE as u64 + 1)?;
    file.set_len(LENGTH as u64)?;
    drop(file);
    let content = pages.content();
    let ends = [PAGE, PAGE + 1, 3 * PAGE].map(|index| content[index]);
    assert_eq!(ends, [7, 0, 0]);
    Ok(())
}

/// Un file senza nome che si allunga a ogni nuova parte da vedere, come fa Mesa con la memoria della scheda grafica.
fn check_growing_memory() -> io::Result<()> {
    const SHARED: c_int = 1;
    const FIXED_NO_REPLACE: c_int = 0x10_0000;
    /// Con una copia a ogni passo servirebbe più della memoria concessa.
    const LARGE: usize = 3 << 20;
    const STEPS: usize = 16;
    // SAFETY: il nome termina con uno zero.
    let file = unsafe { memfd_create(c"cresce".as_ptr(), 0) };
    done(file.min(0))?;
    // SAFETY: il file è appena stato creato, e non è di nessun altro.
    let file = unsafe { File::from_raw_fd(file) };
    let mut end = 0;
    let mut add = |length: usize| {
        let start = end;
        end += length;
        file.set_len(end as u64)?;
        let null = ptr::null_mut();
        Pages::map(null, length, READ | WRITE, SHARED, file.as_raw_fd(), start)
    };
    let mut small = vec![add(PAGE)?];
    let mut large = add(LARGE)?;
    large.content().fill(5);
    for step in 0..STEPS {
        let mut pages = add(PAGE)?;
        pages.content().fill(step as u8);
        small.push(pages);
    }
    // Altra memoria poco dopo l'ultima parte, se lì è libero: il file che cresce non deve toccarla.
    let last = small.last().map_or(ptr::null_mut(), |pages| pages.0);
    let place = last.wrapping_byte_add(8 * PAGE);
    let mut other = Pages::at(place, PAGE, READ | WRITE, ANONYMOUS | FIXED_NO_REPLACE).ok();
    if let Some(other) = &mut other {
        other.content().fill(9);
    }
    for step in STEPS..2 * STEPS {
        let mut pages = add(PAGE)?;
        assert!(pages.content().iter().all(|byte| *byte == 0));
        pages.content().fill(step as u8);
        small.push(pages);
    }
    if let Some(other) = &mut other {
        assert!(other.content().iter().all(|byte| *byte == 9));
    }
    assert!(large.content().iter().all(|byte| *byte == 5));
    for (step, pages) in small[1..].iter_mut().enumerate() {
        assert!(pages.content().iter().all(|byte| *byte == step as u8));
    }
    Ok(())
}

/// Richieste errate: ricevono un errore e il programma prosegue.
fn check_errors() {
    const WRITE_CALL: c_long = by_machine(1, 64);
    const CLOCK_GETTIME: c_long = by_machine(228, 113);
    const NOT_EXISTING: c_long = 5000;
    const IO_URING_SETUP: c_long = 425;
    let call = |number: c_long, first: usize, second: usize, third: usize| {
        // SAFETY: gli indirizzi sono errati o assenti: nessuna memoria valida viene modificata.
        let result = unsafe { syscall(number, first, second, third) };
        if result == -1 {
            io::Error::last_os_error().raw_os_error().unwrap_or(-1)
        } else {
            0
        }
    };
    let text = b"testo";
    let start = text.as_ptr().expose_provenance();
    for address in [0, 8, 1 << 47, usize::MAX - 2, usize::MAX / 2] {
        assert_eq!(call(WRITE_CALL, 1, address, 5), FAULT);
        assert_eq!(call(CLOCK_GETTIME, 1, address, 0), FAULT);
    }
    assert_eq!(call(WRITE_CALL, 1, start, usize::MAX), FAULT);
    // Un testo costante si può leggere, ma non modificare.
    assert_eq!(call(CLOCK_GETTIME, 1, start & !7, 0), FAULT);
    assert_eq!(call(WRITE_CALL, 77, start, 5), BAD_FILE);
    assert_eq!(call(WRITE_CALL, 0, start, 5), 0);
    for _ in 0..3 {
        assert_eq!(call(IO_URING_SETUP, 1, 0, 0), NO_CALL);
        assert_eq!(call(NOT_EXISTING, 0, 0, 0), NO_CALL);
    }
    io::stderr()
        .write_all(b"Richieste errate rifiutate\n")
        .unwrap();
}

//! Prove della memoria a indirizzi scelti e delle istruzioni `syscall`, con cui un programma ne esegue uno di
//! un altro sistema.

use core::arch::naked_asm;
use core::cell::UnsafeCell;
use core::mem;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use core::time::Duration;

use nova_rt::ipc::{Event, wait};
use nova_rt::pipe;
use nova_rt::placed::{
    SharedPages, interrupt_on, interrupted, place, protect, redirect_calls, remove,
};
use nova_rt::process::Outcome;
use nova_rt::thread::{self, Thread};
use nova_rt::{CallError, MAX_SHARED_PAGES, PLACED_END, PLACED_START, PlacedAccess, Rights};

use crate::PAGE;
use crate::ipc::{expect, ok};

/// Dove iniziano molti programmi per Linux.
const ADDRESS: usize = 0x40_0000;
/// Funzione che mette 39 in `rax`, esegue `syscall` e ritorna.
const CODE: [u8; 10] = [0x48, 0xc7, 0xc0, 39, 0, 0, 0, 0x0f, 0x05, 0xc3];
const NONE: PlacedAccess = PlacedAccess {
    read: false,
    write: false,
    execute: false,
};
const READ: PlacedAccess = PlacedAccess { read: true, ..NONE };
const WRITE: PlacedAccess = PlacedAccess {
    write: true,
    ..READ
};
const EXECUTE: PlacedAccess = PlacedAccess {
    execute: true,
    ..READ
};
const STACK: usize = 16 * 1024;

/// Uso della memoria da cui un programma non deve tornare.
pub(crate) const REACH_HIDDEN: u64 = 1;
pub(crate) const WRITE_CODE: u64 = 2;
pub(crate) const EXECUTE_DATA: u64 = 3;
pub(crate) const CALL_UNHANDLED: u64 = 4;
pub(crate) const USE_TOO_MUCH: u64 = 5;
/// Da avviare con una copia di questa memoria, vedere [`prepare_copy`].
pub(crate) const CHECK_COPY: u64 = 6;
/// Da avviare con l'handle di questo programma.
pub(crate) const COPY: u64 = 7;

#[repr(align(16))]
struct Stack(UnsafeCell<[u8; STACK]>);

// SAFETY: lo usa solo `receive`, da un thread alla volta, mai tramite riferimenti.
unsafe impl Sync for Stack {}

static CALL_STACK: Stack = Stack(UnsafeCell::new([0; STACK]));

/// Riceve le istruzioni `syscall`: registri e stack tornano quelli di prima, tranne `rax`.
#[unsafe(naked)]
unsafe extern "C" fn receive() {
    naked_asm!(
        "push r11",
        "push rcx",
        "push rdi",
        "push rsi",
        "push rdx",
        "push r10",
        "push r8",
        "push r9",
        "mov rsi, rdi",
        "mov rdi, rax",
        "mov rdx, r11",
        "call {answer}",
        "pop r9",
        "pop r8",
        "pop r10",
        "pop rdx",
        "pop rsi",
        "pop rdi",
        "pop rcx",
        "pop rsp",
        "jmp rcx",
        answer = sym answer,
    )
}

/// Riceve le interruzioni: tutti i registri tornano quelli di prima.
#[unsafe(naked)]
unsafe extern "C" fn receive_interruption() {
    naked_asm!(
        "sub rsp, 16",
        "push rax",
        "push rcx",
        "push rdx",
        "push rsi",
        "push rdi",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "lea rdi, [rsp + 72]",
        "sub rsp, 8",
        "call {answer}",
        "add rsp, 8",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop rcx",
        "pop rax",
        "popfq",
        "pop rsp",
        // Oltre ai byte sotto lo stack che il programma può usare senza spostarlo.
        "ret 128",
        answer = sym answer_interruption,
    )
}

/// Interruzioni ricevute. [`LOOP`] prosegue finché resta zero.
static INTERRUPTIONS: AtomicU64 = AtomicU64::new(0);

/// Sullo stack di prima lascia l'indirizzo da cui riprendere.
extern "C" fn answer_interruption(target: &mut [u64; 2]) {
    let position = interrupted();
    let code = ADDRESS as u64..ADDRESS as u64 + LOOP.len() as u64;
    assert!(code.contains(&position.instruction), "istruzione errata");
    let stack = position.stack - 136;
    // SAFETY: lo stack del programma interrotto prosegue sotto i byte che può usare senza spostarlo.
    unsafe {
        core::ptr::with_exposed_provenance_mut::<u64>(stack as usize).write(position.instruction)
    };
    *target = [position.flags, stack];
    INTERRUPTIONS.fetch_add(1, Ordering::Release);
}

/// Funzione che attende un valore all'indirizzo in `rdi` senza chiamare il sistema, poi restituisce la somma di
/// due registri che nessuna funzione conserva:
/// `mov ecx, 40`, `mov r11d, 2`, `cmp qword ptr [rdi], 0`, `je` indietro, `lea rax, [rcx + r11]`, `ret`.
const LOOP: [u8; 22] = [
    0xb9, 40, 0, 0, 0, 0x41, 0xbb, 2, 0, 0, 0, 0x48, 0x83, 0x3f, 0, 0x74, 0xfa, 0x4a, 0x8d, 0x04,
    0x19, 0xc3,
];

/// Interruzioni di un programma che calcola senza chiamare il sistema.
fn check_interruptions() {
    write_code(LOOP);
    // SAFETY: nessun riferimento indica questa memoria.
    ok(unsafe { protect(ADDRESS, PAGE, EXECUTE) });
    // SAFETY: la funzione conserva i registri; lo stack serve solo a lei e a `receive`, mai insieme.
    let interrupt = |events, deadline| unsafe {
        interrupt_on(receive_interruption as *const () as usize, events, deadline)
    };
    let run = || {
        INTERRUPTIONS.store(0, Ordering::Release);
        run_code(INTERRUPTIONS.as_ptr().addr() as u64)
    };
    let events = [ok(Event::new()), ok(Event::new())];
    for event in &events {
        ok(interrupt([Some(&events[0]), Some(&events[1])], None));
        // Già segnalato: arriva appena il programma parte.
        ok(event.signal());
        assert!(run() == 42, "registri persi");
        // L'interruzione lo ha consumato.
        expect(wait(&[&event.0], Some(Duration::ZERO)), CallError::TimedOut);
    }
    // Una scadenza, e la fine di chi segnala mentre il programma calcola già.
    let deadline = nova_rt::now() + Duration::from_millis(20);
    ok(interrupt([None, None], Some(deadline)));
    assert!(run() == 42, "registri persi");
    assert!(nova_rt::now() >= deadline, "interruzione in anticipo");
    assert!(
        INTERRUPTIONS.load(Ordering::Acquire) == 1,
        "scadenza ripetuta"
    );
    // Fuori da quella memoria nessuna interruzione.
    ok(interrupt([Some(&events[0]), None], None));
    ok(events[0].signal());
    let end = nova_rt::now() + Duration::from_millis(20);
    while nova_rt::now() < end {}
    assert!(
        INTERRUPTIONS.load(Ordering::Acquire) == 1,
        "interrotto altrove"
    );
    // SAFETY: con un indirizzo nullo non riceve più nulla.
    ok(unsafe { interrupt_on(0, [None, None], None) });
    // SAFETY: nessuno esegue questa memoria.
    ok(unsafe { protect(ADDRESS, PAGE, WRITE) });
}

extern "C" fn answer(number: u64, argument: u64, stack: u64) -> u64 {
    let here = (&raw const argument).addr();
    let range = CALL_STACK.0.get().addr();
    assert!((range..range + STACK).contains(&here), "stack errato");
    assert!(stack != 0 && stack as usize != here, "stack precedente");
    number * 1000 + argument
}

/// La memoria deve essere scrivibile.
fn write_code<const LENGTH: usize>(code: [u8; LENGTH]) {
    let target = core::ptr::with_exposed_provenance_mut::<[u8; LENGTH]>(ADDRESS);
    // SAFETY: nessun altro usa questa memoria. Se non è scrivibile il processo termina.
    unsafe { target.write_volatile(code) };
}

fn run_code(argument: u64) -> u64 {
    let code = core::ptr::with_exposed_provenance::<()>(ADDRESS);
    // SAFETY: l'indirizzo contiene `CODE`, una funzione che rispetta questa convenzione. Se la memoria non è
    // eseguibile il processo termina, come si aspetta la prova.
    let function = unsafe { mem::transmute::<*const (), extern "C" fn(u64) -> u64>(code) };
    function(argument)
}

fn first_byte() -> u8 {
    // SAFETY: come sopra, la memoria assente termina il processo.
    unsafe { core::ptr::with_exposed_provenance::<u8>(ADDRESS).read_volatile() }
}

/// Prenota più pagine di quante ne abbia il programma e ne usa una ogni tanto, al massimo `count`.
fn reserve(count: usize) {
    const START: usize = 1 << 30;
    const PART: usize = 100;
    const PARTS: usize = 20;
    for part in 0..PARTS {
        ok(place(START + part * PART * PAGE, PART * PAGE, WRITE));
    }
    for page in (0..PART * PARTS).rev().take(count) {
        let address = START + page * PAGE + 5;
        let target = core::ptr::with_exposed_provenance_mut::<u8>(address);
        // SAFETY: la memoria è appena stata aggiunta e nessun altro la usa. Se le pagine sono finite il
        // processo termina, come si aspetta la prova.
        unsafe {
            assert!(target.read_volatile() == 0, "memoria non azzerata");
            target.write_volatile(9);
        }
    }

    // Anche il kernel può essere il primo a usare una pagina, o due insieme. I permessi restano quelli.
    let (reader, writer) = ok(pipe::create());
    let part = |page: usize| {
        let address = START + page * PAGE - 16;
        // SAFETY: come sopra: ogni riferimento finisce con la chiamata a cui serve.
        unsafe { &mut *core::ptr::with_exposed_provenance_mut::<[u8; 32]>(address) }
    };
    ok(writer.write(part(3)));
    ok(writer.write(&[7; 32]));
    assert!(
        reader.read(part(6)) == Ok(32) && *part(6) == [0; 32],
        "memoria non azzerata"
    );
    assert!(
        reader.read(part(9)) == Ok(32) && *part(9) == [7; 32],
        "dati assenti"
    );
    ok(writer.write(&[7; 32]));
    // SAFETY: nessuno usa questa pagina.
    ok(unsafe { protect(START + 12 * PAGE, PAGE, READ) });
    expect(reader.read(part(12)), CallError::Address);
    // SAFETY: come sopra.
    ok(unsafe { remove(START, PART * PARTS * PAGE) });
}

/// Un programma normale non può scegliere gli indirizzi.
pub(crate) fn expect_refusal() {
    expect(place(ADDRESS, PAGE, READ), CallError::Address);
}

const COPIED: usize = 1 << 31;

/// Prepara la memoria di cui [`check_copy`] si aspetta una copia.
fn prepare_copy() {
    ok(place(COPIED, 3 * PAGE, WRITE));
    ok(place(COPIED + 4 * PAGE, PAGE, READ));
    let target = core::ptr::with_exposed_provenance_mut::<u8>(COPIED + 5);
    // SAFETY: la memoria è appena stata aggiunta e nessun altro la usa.
    unsafe { target.write_volatile(77) };
    // SAFETY: come sopra.
    ok(unsafe { protect(COPIED, PAGE, NONE) });
}

/// Memoria condivisa in cui originale e copia si scrivono. Il primo numero indica a chi tocca.
const COMMON: usize = 3 << 30;

fn common(offset: usize) -> &'static AtomicU32 {
    let source = core::ptr::with_exposed_provenance_mut::<u32>(COMMON + offset);
    // SAFETY: la memoria esiste finché dura la prova, è allineata e la si usa solo così.
    unsafe { AtomicU32::from_ptr(source) }
}

/// Aggiunge memoria condivisa in due posti, con una parte in comune.
fn prepare_common() -> SharedPages {
    let pages = ok(SharedPages::new());
    ok(pages.place(5, COMMON, 4 * PAGE, WRITE));
    ok(pages.place(7, COMMON + 8 * PAGE, 4 * PAGE, WRITE));
    common(2 * PAGE + 4).store(12, Ordering::SeqCst);
    assert!(
        common(8 * PAGE + 4).load(Ordering::SeqCst) == 12,
        "parti diverse"
    );
    assert!(
        common(3 * PAGE).load(Ordering::SeqCst) == 0,
        "memoria non azzerata"
    );
    pages
}

/// Attende che il primo numero diventi `value`, che cambia un altro processo.
fn wait_common(value: u32) {
    loop {
        // La seconda parte: per l'attesa conta la memoria, non l'indirizzo.
        let turn = common(8 * PAGE);
        match turn.load(Ordering::SeqCst) {
            now if now == value => return,
            now => ok(thread::wait(turn, now, Some(Duration::from_secs(20)))),
        }
    }
}

fn set_common(value: u32) {
    common(2 * PAGE).store(value, Ordering::SeqCst);
    thread::wake(common(2 * PAGE));
}

/// La copia di un processo usa la stessa memoria, non una sua.
fn check_common() {
    let turn = common(8 * PAGE).load(Ordering::SeqCst);
    // Pagina che l'altro non ha mai usato, e una che ha già modificato.
    common(3 * PAGE + 8).store(turn + 1, Ordering::SeqCst);
    assert!(common(9 * PAGE + 8).load(Ordering::SeqCst) == turn + 1);
    assert!(
        common(8 * PAGE + 4).load(Ordering::SeqCst) == 12,
        "memoria non condivisa"
    );
    // Il kernel la usa come le altre.
    let (reader, writer) = ok(pipe::create());
    ok(writer.write(&[9; 4]));
    // SAFETY: la memoria esiste, e il riferimento finisce con la chiamata.
    let target = unsafe { &mut *core::ptr::with_exposed_provenance_mut::<[u8; 4]>(COMMON + PAGE) };
    assert!(reader.read(target) == Ok(4), "lettura non riuscita");
    for value in (turn + 1..turn + 60).step_by(2) {
        set_common(value);
        wait_common(value + 1);
    }
    // Togliere la propria parte non riguarda l'altro.
    // SAFETY: non la usa più nessuno in questo processo.
    ok(unsafe { remove(COMMON, 2 * PAGE) });
    ok(place(COMMON, 2 * PAGE, WRITE));
    assert!(
        common(PAGE).load(Ordering::SeqCst) == 0,
        "memoria privata non azzerata"
    );
    common(PAGE).store(1, Ordering::SeqCst);
}

/// Copie avviate mentre altri thread modificano la memoria.
const COPIES: usize = 40;

/// L'altra parte di [`check_common`], per tutte le copie.
extern "C" fn answer_common(copies: usize) -> ! {
    for value in (1..60 * copies as u32).step_by(2) {
        wait_common(value);
        set_common(value + 1);
    }
    // SAFETY: nessuno usa dati di questo stack.
    unsafe { thread::exit() }
}

/// Richieste errate per la memoria condivisa, e permessi.
fn refuse_common(pages: &SharedPages) {
    let free = COMMON + 32 * PAGE;
    let end = PLACED_END as usize;
    for (address, length) in [
        (0, PAGE),
        (end, PAGE),
        (free + 1, PAGE),
        (free, 1),
        (free, 0),
        (free, usize::MAX - PAGE + 1),
        (COMMON, PAGE),
        (COMMON - PAGE, 2 * PAGE),
    ] {
        expect(pages.place(0, address, length, WRITE), CallError::Address);
    }
    for first in [MAX_SHARED_PAGES, MAX_SHARED_PAGES - 1, u64::MAX] {
        expect(
            pages.place(first, free, 2 * PAGE, WRITE),
            CallError::Address,
        );
    }
    expect(pages.place(0, free, PAGE, EXECUTE), CallError::Address);
    ok(pages.place(MAX_SHARED_PAGES - 1, free, PAGE, WRITE));
    common(32 * PAGE).store(1, Ordering::SeqCst);
    // SAFETY: nessun riferimento indica questa memoria.
    expect(unsafe { protect(free, PAGE, EXECUTE) }, CallError::Address);
    // SAFETY: come sopra.
    ok(unsafe { remove(free, PAGE) });

    // Chi può solo leggere non ottiene la scrittura nemmeno dopo.
    let reading = SharedPages(ok(pages.0.duplicate(Rights::READ)));
    expect(reading.place(5, free, PAGE, WRITE), CallError::Rights);
    ok(reading.place(5, free, PAGE, READ));
    // SAFETY: come sopra.
    expect(unsafe { protect(free, PAGE, WRITE) }, CallError::Address);
    let writing = SharedPages(ok(pages.0.duplicate(Rights::WRITE)));
    expect(writing.place(5, free + PAGE, PAGE, READ), CallError::Rights);
    // Togliendo il centro restano le due estremità, ognuna al suo posto.
    // SAFETY: come sopra.
    ok(unsafe { remove(free, PAGE) });
    ok(pages.place(5, free, 5 * PAGE, WRITE));
    // SAFETY: come sopra.
    ok(unsafe { remove(free + PAGE, 2 * PAGE) });
    common(32 * PAGE).store(21, Ordering::SeqCst);
    common(35 * PAGE).store(22, Ordering::SeqCst);
    assert!(common(0).load(Ordering::SeqCst) == 21, "parte spostata");
    assert!(
        common(3 * PAGE).load(Ordering::SeqCst) == 22,
        "parte spostata"
    );
    // SAFETY: come sopra.
    unsafe {
        ok(remove(free, PAGE));
        ok(remove(free + 3 * PAGE, 2 * PAGE));
    }
    common(0).store(0, Ordering::SeqCst);
    common(3 * PAGE).store(0, Ordering::SeqCst);
}

/// Un contenuto definitivo si può eseguire, e nessuno lo può più cambiare.
fn check_sealed() {
    /// Funzione che restituisce 42.
    const ANSWER: [u8; 6] = [0xb8, 42, 0, 0, 0, 0xc3];
    let first = COMMON + 64 * PAGE;
    let second = first + 4 * PAGE;
    let pages = ok(SharedPages::new());
    ok(pages.place(0, first, 2 * PAGE, WRITE));
    let target = core::ptr::with_exposed_provenance_mut::<[u8; 6]>(first);
    // SAFETY: la memoria esiste e la usa solo questa funzione.
    unsafe { target.write_volatile(ANSWER) };
    expect(pages.seal(), CallError::Busy);
    // SAFETY: nessun riferimento indica questa memoria.
    unsafe {
        // Togliere la scrittura non basta: potrebbe tornare.
        ok(protect(first, 2 * PAGE, READ));
        expect(pages.seal(), CallError::Busy);
        ok(remove(first, PAGE));
        expect(pages.seal(), CallError::Busy);
        ok(remove(first + PAGE, PAGE));
    }
    let reading = SharedPages(ok(pages.0.duplicate(Rights::READ)));
    expect(reading.seal(), CallError::Rights);
    ok(reading.place(0, second, PAGE, READ));
    // SAFETY: come sopra.
    expect(
        unsafe { protect(second, PAGE, EXECUTE) },
        CallError::Address,
    );
    ok(pages.seal());
    ok(pages.seal());
    // SAFETY: come sopra.
    unsafe {
        ok(protect(second, PAGE, EXECUTE));
        expect(protect(second, PAGE, WRITE), CallError::Address);
    }
    expect(pages.place(0, first, PAGE, WRITE), CallError::Address);
    ok(pages.place(0, first, 2 * PAGE, EXECUTE));
    // SAFETY: come sopra.
    expect(unsafe { protect(first, PAGE, WRITE) }, CallError::Address);
    for address in [first, second] {
        let code = core::ptr::with_exposed_provenance::<()>(address);
        // SAFETY: a quell'indirizzo c'è `ANSWER`, che rispetta la convenzione e si può eseguire.
        let answer = unsafe { core::mem::transmute::<*const (), extern "C" fn() -> u32>(code) };
        assert!(answer() == 42, "codice errato");
    }
    // SAFETY: come sopra.
    unsafe {
        ok(remove(first, 2 * PAGE));
        ok(remove(second, PAGE));
    }
}

fn check_copy() {
    check_common();
    // SAFETY: questa memoria esiste, e nessun altro la usa.
    ok(unsafe { protect(COPIED, PAGE, WRITE) });
    for (offset, expected) in [(5, 77), (6, 0), (PAGE, 0), (4 * PAGE, 0)] {
        let source = core::ptr::with_exposed_provenance_mut::<u8>(COPIED + offset);
        // SAFETY: come sopra.
        let value = unsafe { source.read_volatile() };
        assert!(value == expected, "copia errata");
    }
    // Anche il kernel, quando scrive per conto di un programma, lascia intatto l'originale.
    let (reader, writer) = ok(pipe::create());
    ok(writer.write(&[5; 8]));
    // SAFETY: come sopra: il riferimento finisce con la chiamata.
    let target =
        unsafe { &mut *core::ptr::with_exposed_provenance_mut::<[u8; 8]>(COPIED + PAGE + 8) };
    assert!(reader.read(target) == Ok(8), "lettura non riuscita");
    // SAFETY: come sopra. L'originale non deve cambiare.
    unsafe { core::ptr::with_exposed_provenance_mut::<u8>(COPIED + 5).write_volatile(1) };
    expect(place(COPIED + 2 * PAGE, PAGE, WRITE), CallError::Address);
    ok(place(COPIED + 3 * PAGE, PAGE, WRITE));
}

static STOPPED: AtomicBool = AtomicBool::new(false);

/// Una modifica non deve andare persa, nemmeno mentre la pagina diventa in comune.
extern "C" fn keep_writing(address: usize) -> ! {
    let target = core::ptr::with_exposed_provenance_mut::<u64>(address);
    let mut value = 0;
    while !STOPPED.load(Ordering::Relaxed) {
        for _ in 0..1000 {
            // SAFETY: la memoria esiste e questo numero lo usa solo questo thread.
            unsafe {
                assert!(target.read_volatile() == value, "modifica persa");
                value += 1;
                target.write_volatile(value);
            }
        }
    }
    // SAFETY: nessuno usa dati di questo stack.
    unsafe { thread::exit() }
}

/// Un processo parte con una copia della memoria di questo.
pub(crate) fn copy_to(start: impl Fn() -> Outcome) {
    prepare_copy();
    let pages = prepare_common();
    refuse_common(&pages);
    check_sealed();
    // La memoria resta anche senza il suo handle.
    drop(pages);
    // SAFETY: il thread usa solo memoria condivisa.
    let answering = ok(unsafe { Thread::start(0, answer_common, 2 + COPIES) });
    for _ in 0..2 {
        assert!(start() == Outcome::Exited(0), "memoria non copiata");
    }
    // Altri thread modificano la stessa pagina mentre la si copia.
    STOPPED.store(false, Ordering::Relaxed);
    let writers = [0, 8].map(|offset| {
        // SAFETY: il thread usa solo un numero che nessun altro usa.
        ok(unsafe { Thread::start(0, keep_writing, COPIED + 2 * PAGE + offset) })
    });
    for _ in 0..COPIES {
        assert!(start() == Outcome::Exited(0), "memoria non copiata");
    }
    STOPPED.store(true, Ordering::Relaxed);
    for writer in &writers {
        ok(wait(&[&writer.0], None));
    }
    ok(wait(&[&answering.0], None));
    assert!(
        common(PAGE).load(Ordering::SeqCst) == 0x0909_0909,
        "memoria cambiata"
    );
    // SAFETY: nessuno la usa più.
    unsafe {
        ok(remove(COMMON, 4 * PAGE));
        ok(remove(COMMON + 8 * PAGE, 4 * PAGE));
    }
    let source = core::ptr::with_exposed_provenance_mut::<u8>(COPIED + 5);
    // SAFETY: come in `prepare_copy`.
    ok(unsafe { protect(COPIED, PAGE, READ) });
    // SAFETY: come sopra.
    let value = unsafe { source.read_volatile() };
    assert!(value == 77, "originale modificato");
    // SAFETY: come sopra.
    let value = unsafe { source.add(PAGE + 3).read_volatile() };
    assert!(value == 0, "originale modificato dal kernel");
    // SAFETY: come sopra.
    ok(unsafe { remove(COPIED, 3 * PAGE) });
    // SAFETY: come sopra.
    ok(unsafe { remove(COPIED + 4 * PAGE, PAGE) });
}

pub(crate) fn use_placed(misuse: u64) {
    if misuse == CHECK_COPY {
        check_copy();
        return;
    }
    ok(place(ADDRESS, PAGE, WRITE));
    write_code(CODE);
    let change = |access| {
        // SAFETY: nessun riferimento indica questa memoria.
        unsafe { protect(ADDRESS, PAGE, access) }
    };
    match misuse {
        0 => {}
        REACH_HIDDEN => {
            ok(change(NONE));
            first_byte();
            return;
        }
        WRITE_CODE => {
            ok(change(EXECUTE));
            // SAFETY: il processo termina prima di modificare qualcosa.
            unsafe { core::ptr::with_exposed_provenance_mut::<u8>(ADDRESS).write_volatile(0) };
            return;
        }
        EXECUTE_DATA => {
            run_code(0);
            return;
        }
        USE_TOO_MUCH => {
            reserve(usize::MAX);
            return;
        }
        _ => {
            ok(change(EXECUTE));
            run_code(0);
            return;
        }
    }
    reserve(8);

    ok(change(EXECUTE));
    let end = CALL_STACK.0.get().addr() + STACK;
    // SAFETY: `receive` rispetta le regole della chiamata e lo stack serve solo a lei.
    let redirect = |entry, stack| unsafe { redirect_calls(entry, stack) };
    ok(redirect(receive as *const () as usize, end));
    for argument in 0..1000 {
        assert!(run_code(argument) == 39_000 + argument, "risultato errato");
    }
    expect(redirect(1 << 47, end), CallError::Address);
    expect(redirect(1, usize::MAX), CallError::Address);
    ok(change(WRITE));
    check_interruptions();
    write_code(CODE);
    ok(change(EXECUTE));
    // Un tentativo errato non cambia nulla.
    assert!(run_code(7) == 39_007, "destinazione persa");

    // Il contenuto sopravvive ai cambi di permessi.
    ok(change(NONE));
    ok(change(READ));
    assert!(first_byte() == CODE[0], "contenuto perso");
    expect(
        change(PlacedAccess {
            write: true,
            ..EXECUTE
        }),
        CallError::Argument,
    );

    let end = PLACED_END as usize;
    for (address, length) in [
        (0, PAGE),
        (PLACED_START as usize - PAGE, PAGE),
        (end, PAGE),
        (end - PAGE, 2 * PAGE),
        (ADDRESS + PAGE + 1, PAGE),
        (ADDRESS + PAGE, 1),
        (ADDRESS + PAGE, 0),
        (ADDRESS + PAGE, usize::MAX - PAGE + 1),
        // Già occupata, del tutto o in parte.
        (ADDRESS, PAGE),
        (ADDRESS - PAGE, 2 * PAGE),
    ] {
        expect(place(address, length, WRITE), CallError::Address);
    }
    // SAFETY: nessuno usa questa memoria, che in parte non esiste.
    let results = unsafe { [protect(ADDRESS, 2 * PAGE, WRITE), remove(ADDRESS, 2 * PAGE)] };
    for result in results {
        expect(result, CallError::Address);
    }
    expect(place(end - (1 << 30), 1 << 30, WRITE), CallError::Memory);

    // Le pagine tolte tornano disponibili, azzerate.
    for _ in 0..200 {
        ok(place(ADDRESS + PAGE, 8 * PAGE, WRITE));
        // SAFETY: come sopra.
        ok(unsafe { remove(ADDRESS, 9 * PAGE) });
        ok(place(ADDRESS, PAGE, READ));
        assert!(first_byte() == 0, "contenuto precedente");
    }
}

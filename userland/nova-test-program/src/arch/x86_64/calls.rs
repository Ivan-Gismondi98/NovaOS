//! Istruzioni `syscall` ricevute dal programma stesso, e interruzioni di un calcolo.

use core::arch::naked_asm;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;

use nova_rt::ipc::{Event, wait};
use nova_rt::placed::{interrupt_on, interrupted, protect, redirect_calls};
use nova_rt::{CallError, PlacedAccess};

use crate::PAGE;
use crate::ipc::{expect, ok};
use crate::placed::{ADDRESS, EXECUTE, WRITE, run_code, write_code};

/// Funzione che mette 39 in `rax`, esegue `syscall` e ritorna.
pub(crate) const CODE: [u8; 10] = [0x48, 0xc7, 0xc0, 39, 0, 0, 0, 0x0f, 0x05, 0xc3];
/// Funzione che restituisce 42.
pub(crate) const ANSWER: [u8; 6] = [0xb8, 42, 0, 0, 0, 0xc3];
const STACK: usize = 16 * 1024;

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

/// Controlla le chiamate del codice a [`ADDRESS`], che contiene [`CODE`] e si può eseguire. `change` ne cambia i permessi.
pub(crate) fn check(change: &dyn Fn(PlacedAccess) -> Result<(), CallError>) {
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
}

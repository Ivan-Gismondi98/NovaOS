//! Chiamate per un altro sistema ricevute dal programma stesso, e interruzioni di un calcolo.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;

use nova_rt::ipc::{Event, wait};
use nova_rt::placed::{Position, interrupt_on, interrupted, protect, redirect_calls};
use nova_rt::{CallError, PlacedAccess};

use crate::PAGE;
use crate::arch::calls::{ANSWER, CODE, LOOP, receive, receive_interruption};
use crate::ipc::{expect, ok};
use crate::placed::{ADDRESS, EXECUTE, WRITE, run_code, write_code};

const STACK: usize = 16 * 1024;

#[repr(align(16))]
struct Stack(UnsafeCell<[u8; STACK]>);

// SAFETY: lo usa solo `receive`, da un thread alla volta, mai tramite riferimenti.
unsafe impl Sync for Stack {}

static CALL_STACK: Stack = Stack(UnsafeCell::new([0; STACK]));

/// Interruzioni ricevute. [`LOOP`] prosegue finché resta zero.
static INTERRUPTIONS: AtomicU64 = AtomicU64::new(0);

/// Da chiamare a ogni interruzione. Restituisce dove si trovava il programma.
pub(crate) fn count_interruption() -> Position {
    let position = interrupted();
    let code = ADDRESS as u64..ADDRESS as u64 + LOOP.len() as u64;
    assert!(code.contains(&position.instruction), "istruzione errata");
    INTERRUPTIONS.fetch_add(1, Ordering::Release);
    position
}

/// Interruzioni di un programma che calcola senza chiamare il sistema.
fn check_interruptions() {
    write_code(&LOOP);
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

pub(crate) extern "C" fn answer(number: u64, argument: u64, stack: u64) -> u64 {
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
    // Il processore esegue sempre l'ultimo codice scritto.
    for turn in 0..500 {
        let (code, expected) = if turn % 2 == 0 {
            (ANSWER.as_slice(), 42)
        } else {
            (CODE.as_slice(), 39_001)
        };
        ok(change(WRITE));
        write_code(code);
        ok(change(EXECUTE));
        assert!(run_code(1) == expected, "codice precedente");
    }
    ok(change(WRITE));
    check_interruptions();
    write_code(&CODE);
    ok(change(EXECUTE));
    // Un tentativo errato non cambia nulla.
    assert!(run_code(7) == 39_007, "destinazione persa");
}

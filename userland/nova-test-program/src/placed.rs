//! Prove della memoria a indirizzi scelti e delle istruzioni `syscall`, con cui un programma ne esegue uno di
//! un altro sistema.

use core::arch::naked_asm;
use core::cell::UnsafeCell;
use core::mem;

use nova_rt::placed::{place, protect, redirect_calls, remove};
use nova_rt::{CallError, PLACED_END, PLACED_START, PlacedAccess};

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

extern "C" fn answer(number: u64, argument: u64, stack: u64) -> u64 {
    let here = (&raw const argument).addr();
    let range = CALL_STACK.0.get().addr();
    assert!((range..range + STACK).contains(&here), "stack errato");
    assert!(stack != 0 && stack as usize != here, "stack precedente");
    number * 1000 + argument
}

fn write_code() {
    ok(place(ADDRESS, PAGE, WRITE));
    let target = core::ptr::with_exposed_provenance_mut::<[u8; CODE.len()]>(ADDRESS);
    // SAFETY: la memoria è appena stata aggiunta e nessun altro la usa.
    unsafe { target.write_volatile(CODE) };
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

/// Un programma normale non può scegliere gli indirizzi.
pub(crate) fn expect_refusal() {
    expect(place(ADDRESS, PAGE, READ), CallError::Address);
}

pub(crate) fn use_placed(misuse: u64) {
    write_code();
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
        _ => {
            ok(change(EXECUTE));
            run_code(0);
            return;
        }
    }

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

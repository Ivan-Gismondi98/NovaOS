//! Passaggio ai programmi e ritorno.
//!
//! Un programma rientra nel kernel in tre modi: una chiamata, un errore o un interrupt. Il processore passa allora allo
//! stack del kernel, che è rimasto nel punto salvato da [`run_user`]. Per chiudere il programma, [`leave_user`] torna a
//! quel punto.

use core::arch::{asm, naked_asm};
use core::mem::{self, offset_of};
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

use super::exceptions::{self, Frame};
use super::{Context, disable_interrupts, read_register};

/// Numero dell'istruzione `svc` con cui un programma chiama il kernel. Lo indica anche `nova-abi`.
pub(super) const SYSTEM_CALL: u16 = 0x80;

/// Chiamata di un programma: numero e argomenti, tutti da verificare.
#[derive(Clone, Copy, Debug)]
pub struct SystemCall {
    pub number: u64,
    pub arguments: [u64; 3],
}

/// Istruzione `svc #0`, con cui i programmi per Linux chiamano il loro kernel.
pub const FAST_CALL: [u8; 4] = [0x01, 0x00, 0x00, 0xd4];

/// Dove prosegue un programma dopo un'istruzione [`FAST_CALL`].
#[derive(Clone, Copy, Debug)]
pub struct Redirection {
    pub entry: u64,
    pub stack: u64,
}

impl Redirection {
    /// Sempre `None`: proseguire altrove senza perdere alcun registro richiede su ARM64 un meccanismo diverso da quello
    /// di x86-64, che manca ancora. Un programma che esegue [`FAST_CALL`] viene chiuso.
    #[must_use]
    pub fn new(_entry: u64, _stack: u64) -> Option<Self> {
        None
    }
}

/// Dove si trova un programma interrotto.
#[derive(Clone, Copy, Debug)]
pub struct Position {
    pub instruction: u64,
    pub stack: u64,
    pub flags: u64,
}

impl Position {
    /// Di un programma mai interrotto.
    pub const START: Self = Self {
        instruction: 0,
        stack: 0,
        flags: 0,
    };
}

type OnReturn = fn(Option<Position>) -> Option<Redirection>;

static ON_CALL: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());
static ON_RETURN: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());

/// Registra le funzioni del kernel.
///
/// `on_call` riceve ogni chiamata, con gli interrupt disabilitati, e ne restituisce il risultato.
/// `on_return` viene chiamata prima di tornare a un programma. Dopo un interrupt riceve anche il punto in cui
/// riprende.
/// La terza funzione riguarda [`FAST_CALL`] e non serve finché non esiste alcuna [`Redirection`].
pub fn set_user_handlers(
    on_call: fn(SystemCall) -> u64,
    on_return: OnReturn,
    _on_invalid: fn(u64) -> Option<Redirection>,
) {
    ON_CALL.store(on_call as *mut (), Ordering::Relaxed);
    ON_RETURN.store(on_return as *mut (), Ordering::Relaxed);
}

pub(super) fn system_call(number: u64, arguments: [u64; 3]) -> u64 {
    let handler = ON_CALL.load(Ordering::Relaxed);
    assert!(!handler.is_null(), "chiamata prima dell'avvio dei processi");
    // SAFETY: `set_user_handlers` vi scrive soltanto una funzione di questo tipo.
    let handler = unsafe { mem::transmute::<*mut (), fn(SystemCall) -> u64>(handler) };
    let result = handler(SystemCall { number, arguments });
    // Il ritorno ripristina i registri: un interrupt nel mezzo non deve trovarli a metà.
    let _ = disable_interrupts();
    before_return(None);
    result
}

pub(super) fn before_return(position: Option<Position>) {
    let handler = ON_RETURN.load(Ordering::Relaxed);
    if handler.is_null() {
        return;
    }
    // SAFETY: `set_user_handlers` vi scrive soltanto una funzione di questo tipo.
    let handler = unsafe { mem::transmute::<*mut (), OnReturn>(handler) };
    let redirection = handler(position);
    assert!(redirection.is_none(), "destinazione non prevista");
}

/// Prepara il processore corrente a eseguire il programma del thread che sta per riprendere. `thread_pointer` è
/// l'indirizzo dei dati del thread, vedere [`set_thread_pointer`].
///
/// Lo stack del kernel non serve: il ritorno al programma lo lascia già nel punto salvato.
///
/// # Safety
///
/// `saved` deve venire dalla chiamata a [`run_user`] di quel thread, ancora in corso. Gli interrupt
/// devono essere disabilitati.
pub unsafe fn set_user_stack(_saved: &Context, thread_pointer: u64) {
    set_thread_pointer(thread_pointer);
}

/// Primo indirizzo che un programma non può usare.
const USER_END: u64 = 1 << 47;

/// Stabilisce sul processore corrente il registro `TPIDR_EL0`, che i programmi usano per i dati di ogni thread.
///
/// # Panics
///
/// Se l'indirizzo non appartiene alla metà inferiore.
pub fn set_thread_pointer(address: u64) {
    assert!(address < USER_END, "puntatore del thread non valido");
    // SAFETY: il kernel usa questo registro solo dopo un errore da cui non può riprendere.
    unsafe { asm!("msr tpidr_el0, {}", in(reg) address, options(nostack, preserves_flags)) };
}

/// Copia memoria che un programma può modificare nello stesso momento: il risultato è allora un
/// miscuglio dei due contenuti.
///
/// # Safety
///
/// `source` deve essere leggibile e `target` scrivibile per `length` byte, senza sovrapporsi.
pub unsafe fn copy_shared(source: *const u8, target: *mut u8, length: usize) {
    // SAFETY: garantito da chi chiama. Per il compilatore è un'operazione unica e opaca, quindi una
    // modifica contemporanea non rende indefinito il comportamento del kernel.
    unsafe {
        asm!(
            "cbz {blocks}, 3f",
            "2:",
            "ldp {first}, {second}, [{source}], #16",
            "stp {first}, {second}, [{target}], #16",
            "subs {blocks}, {blocks}, #1",
            "b.ne 2b",
            "3:",
            "cbz {rest}, 5f",
            "4:",
            "ldrb {first:w}, [{source}], #1",
            "strb {first:w}, [{target}], #1",
            "subs {rest}, {rest}, #1",
            "b.ne 4b",
            "5:",
            blocks = inout(reg) length / 16 => _,
            rest = inout(reg) length % 16 => _,
            source = inout(reg) source => _,
            target = inout(reg) target => _,
            first = out(reg) _,
            second = out(reg) _,
            options(nostack)
        );
    }
}

/// Rende eseguibile ciò che è appena stato scritto: su ARM64 il processore legge le istruzioni da una cache che non
/// segue le scritture. Da chiamare prima che un programma possa eseguire la memoria.
///
/// # Safety
///
/// L'intervallo deve essere leggibile dal kernel.
pub unsafe fn publish_code(start: *const u8, length: usize) {
    // Il campo contiene il logaritmo del numero di parole da 4 byte.
    let line = 4_usize << (read_register!("ctr_el0") >> 16 & 0xf);
    let first = start.addr() & !(line - 1);
    for address in (first..start.addr() + length).step_by(line) {
        // SAFETY: l'istruzione non cambia il contenuto della memoria, leggibile secondo chi chiama.
        unsafe { asm!("dc cvau, {}", in(reg) address, options(nostack, preserves_flags)) };
    }
    // Tutta la cache delle istruzioni: il programma userà indirizzi diversi da questi, e in alcuni processori conta
    // quello. Gli altri processori rileggono le istruzioni al prossimo passaggio a un programma.
    // SAFETY: scarta soltanto copie di istruzioni.
    unsafe {
        asm!(
            "dsb ish",
            "ic ialluis",
            "dsb ish",
            "isb",
            options(nostack, preserves_flags)
        );
    }
}

/// Esegue un programma dall'indirizzo `entry`, con lo stack indicato. I primi tre argomenti
/// sono `arguments`, tutti gli altri registri valgono zero.
/// Ritorna, con gli interrupt disabilitati, quando [`leave_user`] riceve lo stesso `saved`.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati e lo spazio di indirizzamento del programma attivo.
/// `entry` e `stack` devono appartenere alla metà inferiore. `saved` deve restare valido e
/// riservato a questa chiamata; il kernel deve usarlo in [`set_user_stack`] prima di questa
/// chiamata e a ogni ripresa del thread.
pub unsafe fn run_user(saved: *mut Context, entry: u64, stack: u64, arguments: [u64; 3]) {
    // SAFETY: garantito da chi chiama.
    unsafe { enter(saved, entry, stack, &arguments) };
}

/// Salva i registri come [`super::switch_context`], poi passa al livello di eccezione 0. Lo stato del processore vale
/// zero: interrupt abilitati, 64 bit, nessuna lettura in anticipo rispetto alle scritture precedenti.
#[unsafe(naked)]
unsafe extern "C" fn enter(saved: *mut Context, entry: u64, stack: u64, arguments: &[u64; 3]) {
    naked_asm!(
        "sub sp, sp, #96",
        "stp x19, x20, [sp]",
        "stp x21, x22, [sp, #16]",
        "stp x23, x24, [sp, #32]",
        "stp x25, x26, [sp, #48]",
        "stp x27, x28, [sp, #64]",
        "stp x29, x30, [sp, #80]",
        "mov x9, sp",
        "str x9, [x0]",
        "ldp x4, x5, [x3]",
        "ldr x6, [x3, #16]",
        // Nessun valore del kernel deve restare visibile al programma: tutti gli altri registri sono nulli.
        "mov x10, #({size} / 16)",
        "2:",
        "stp xzr, xzr, [sp, #-16]!",
        "subs x10, x10, #1",
        "b.ne 2b",
        "stp x4, x5, [sp]",
        "str x6, [sp, #16]",
        "str x2, [sp, #{stack}]",
        "str x1, [sp, #{instruction}]",
        "b {return_to_user}",
        size = const size_of::<Frame>(),
        stack = const offset_of!(Frame, stack),
        instruction = const offset_of!(Frame, instruction),
        return_to_user = sym exceptions::nova_return_to_user,
    )
}

/// Chiude il programma del thread corrente: l'esecuzione riprende dopo la sua [`run_user`].
///
/// # Safety
///
/// `saved` deve venire dalla chiamata a [`run_user`] di questo thread, ancora in corso. Le funzioni
/// attive tra il rientro nel kernel e questo punto vengono abbandonate: non devono possedere
/// valori da eliminare né blocchi.
pub unsafe fn leave_user(saved: *const Context) -> ! {
    let _ = disable_interrupts();
    // SAFETY: garantito da chi chiama.
    unsafe { leave(saved) }
}

#[unsafe(naked)]
unsafe extern "C" fn leave(saved: *const Context) -> ! {
    naked_asm!(
        "ldr x9, [x0]",
        "mov sp, x9",
        "ldp x19, x20, [sp]",
        "ldp x21, x22, [sp, #16]",
        "ldp x23, x24, [sp, #32]",
        "ldp x25, x26, [sp, #48]",
        "ldp x27, x28, [sp, #64]",
        "ldp x29, x30, [sp, #80]",
        "add sp, sp, #96",
        "ret",
    )
}

//! Passaggio al codice utente e ritorno.
//!
//! Un programma rientra nel kernel in tre modi: una chiamata, un errore o un interrupt. In tutti e
//! tre il codice di ingresso passa allo stack del kernel del thread, sotto il punto salvato da
//! [`run_user`]. Per chiudere il programma, [`leave_user`] torna a quel punto.

use core::arch::{asm, naked_asm};
use core::mem;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

use super::registers;
use super::segments::{self, USER_CODE_SELECTOR, USER_DATA_SELECTOR};
use super::{Context, disable_interrupts, exceptions};

/// Numero con cui un programma chiama il kernel. Lo indica anche `nova-abi`.
pub(super) const SYSTEM_CALL: u8 = 0x80;

/// Chiamata di un programma: numero e argomenti, tutti da verificare.
#[derive(Clone, Copy, Debug)]
pub struct SystemCall {
    pub number: u64,
    pub arguments: [u64; 3],
}

/// Istruzione `syscall`, che il processore rifiuta perché il kernel non la abilita.
pub(super) const FAST_CALL: [u8; 2] = [0x0f, 0x05];
/// Come riconoscerla tra le istruzioni non valide.
pub const FOREIGN_CALL_BYTES: Option<[u8; 2]> = Some(FAST_CALL);

/// Dove prosegue un programma dopo un'istruzione [`FAST_CALL`].
#[derive(Clone, Copy, Debug)]
pub struct Redirection {
    pub entry: u64,
    pub stack: u64,
}

impl Redirection {
    /// `None` se il processore non accetterebbe gli indirizzi.
    #[must_use]
    pub fn new(entry: u64, stack: u64) -> Option<Self> {
        (entry < USER_END && stack < USER_END).then_some(Self { entry, stack })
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
        flags: FLAGS,
    };
}

static ON_CALL: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());
static ON_RETURN: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());
static ON_INVALID: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());

/// Registra le funzioni del kernel.
///
/// `on_call` riceve ogni chiamata, con gli interrupt disabilitati, e ne restituisce il risultato.
/// `on_return` viene chiamata prima di tornare a un programma. Dopo un interrupt riceve anche il punto in cui
/// riprende, e può farlo proseguire altrove senza cambiare gli altri registri.
/// `on_invalid` riceve la posizione di un'istruzione che il processore non ha eseguito, con gli interrupt
/// disabilitati, e può far proseguire il programma altrove.
/// L'ultima funzione serve su ARM64: qui un programma riprende da un punto qualsiasi senza il kernel.
pub fn set_user_handlers(
    on_call: fn(SystemCall) -> u64,
    on_return: fn(Option<Position>) -> Option<Redirection>,
    on_invalid: fn(Position) -> Option<Redirection>,
    _on_resume: fn(u64) -> Option<Position>,
) {
    ON_INVALID.store(on_invalid as *mut (), Ordering::Relaxed);
    ON_CALL.store(on_call as *mut (), Ordering::Relaxed);
    ON_RETURN.store(on_return as *mut (), Ordering::Relaxed);
}

pub(super) fn system_call(number: u64, arguments: [u64; 3]) -> u64 {
    let handler = ON_CALL.load(Ordering::Relaxed);
    assert!(!handler.is_null(), "chiamata prima dell'avvio dei processi");
    // SAFETY: `set_user_handlers` vi scrive soltanto una funzione di questo tipo.
    let handler = unsafe { mem::transmute::<*mut (), fn(SystemCall) -> u64>(handler) };
    let result = handler(SystemCall { number, arguments });
    // Il ritorno ripristina registri e flag: un interrupt nel mezzo non deve trovarli a metà.
    let _ = disable_interrupts();
    let _ = before_return(None);
    result
}

pub(super) fn redirection(position: Position) -> Option<Redirection> {
    let handler = ON_INVALID.load(Ordering::Relaxed);
    if handler.is_null() {
        return None;
    }
    // SAFETY: `set_user_handlers` vi scrive soltanto una funzione di questo tipo.
    let handler =
        unsafe { mem::transmute::<*mut (), fn(Position) -> Option<Redirection>>(handler) };
    handler(position)
}

pub(super) fn before_return(position: Option<Position>) -> Option<Redirection> {
    type Handler = fn(Option<Position>) -> Option<Redirection>;
    let handler = ON_RETURN.load(Ordering::Relaxed);
    if handler.is_null() {
        return None;
    }
    // SAFETY: `set_user_handlers` vi scrive soltanto una funzione di questo tipo.
    let handler = unsafe { mem::transmute::<*mut (), Handler>(handler) };
    handler(position)
}

/// Prepara il processore corrente a interrompere il programma del thread che sta per riprendere.
/// `thread_pointer` è l'indirizzo dei dati del thread, vedere [`set_thread_pointer`].
///
/// # Safety
///
/// `saved` deve venire dalla chiamata a [`run_user`] di quel thread, ancora in corso. Gli interrupt
/// devono essere disabilitati.
pub unsafe fn set_user_stack(saved: &Context, thread_pointer: u64) {
    // SAFETY: sotto il punto salvato lo stack del thread è libero mentre il programma è in
    // esecuzione. A 64 bit i registri di segmento azzerati non servono né al kernel né ai
    // programmi, che possono però modificarli: così un programma non trova i valori di un altro.
    unsafe {
        segments::set_kernel_stack(saved.stack_pointer());
        asm!(
            "mov ds, {zero:x}",
            "mov es, {zero:x}",
            "mov fs, {zero:x}",
            "mov gs, {zero:x}",
            zero = in(reg) 0,
            options(nostack, preserves_flags)
        );
    }
    set_thread_pointer(thread_pointer);
}

/// Primo indirizzo che un programma non può usare.
const USER_END: u64 = 1 << 47;

/// Stabilisce sul processore corrente la base di `fs`, che i programmi usano per i dati di ogni thread.
///
/// # Panics
///
/// Se l'indirizzo non appartiene alla metà inferiore.
pub fn set_thread_pointer(address: u64) {
    const FS_BASE: u32 = 0xc000_0100;
    assert!(address < USER_END, "puntatore del thread non valido");
    // SAFETY: il registro esiste in ogni processore a 64 bit e il kernel non usa `fs`.
    unsafe { registers::write(FS_BASE, address) };
}

/// L'indirizzo dei dati del thread il cui programma è in esecuzione su questo processore: quello stabilito dal kernel,
/// `known`, perché qui il programma non lo può cambiare da sé.
#[must_use]
pub fn thread_pointer(known: u64) -> u64 {
    known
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
            "rep movsq",
            "mov ecx, {rest:e}",
            "rep movsb",
            rest = in(reg) length % 8,
            inout("rcx") length / 8 => _,
            inout("rsi") source => _,
            inout("rdi") target => _,
            options(nostack, preserves_flags)
        );
    }
}

/// Rende eseguibile ciò che è appena stato scritto. Su x86-64 non serve: il processore segue le scritture da sé.
///
/// # Safety
///
/// Nessuna condizione su x86-64.
pub unsafe fn publish_code(_start: *const u8, _length: usize) {}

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
    // SAFETY: garantito da chi chiama. `enter` salva il punto di ritorno, poi `prepare` lo indica al
    // processore prima del passaggio.
    unsafe { enter(saved, entry, stack, prepare, &arguments) };
}

extern "C" fn prepare(saved: &Context) {
    // SAFETY: chiamata da `enter`, con gli interrupt disabilitati e il punto appena salvato. Lo
    // stack usato da questa funzione è già libero quando il programma parte.
    unsafe { segments::set_kernel_stack(saved.stack_pointer()) };
}

/// Flag con cui parte un programma: interrupt abilitati, più il bit sempre attivo.
pub(super) const FLAGS: u64 = 1 << 9 | 1 << 1;

/// Salva i registri come [`super::switch_context`], poi passa al livello di privilegio 3.
#[unsafe(naked)]
unsafe extern "C" fn enter(
    saved: *mut Context,
    entry: u64,
    stack: u64,
    prepare: extern "C" fn(&Context),
    arguments: &[u64; 3],
) {
    naked_asm!(
        "push rbp",
        "push rbx",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "mov [rdi], rsp",
        "mov r12, rsi",
        "mov r13, rdx",
        "mov r14, [r8]",
        "mov r15, [r8 + 8]",
        "mov rbp, [r8 + 16]",
        // Sei registri e l'indirizzo di ritorno: per la chiamata mancano 8 byte.
        "sub rsp, 8",
        "call rcx",
        "add rsp, 8",
        "push {data}",
        "push r13",
        "push {flags}",
        "push {code}",
        "push r12",
        // Codice di errore e numero, che qui non servono.
        "push 0",
        "push 0",
        // Nessun valore del kernel deve restare visibile al programma: tutti gli altri registri sono
        // nulli, nell'ordine di `Frame`.
        "push 0",
        "push 0",
        "push 0",
        "push rbp",
        "push r15",
        "push r14",
        "push 0",
        "push 0",
        "push 0",
        "push 0",
        "push 0",
        "push 0",
        "push 0",
        "push 0",
        "push 0",
        "jmp {return_to_user}",
        data = const USER_DATA_SELECTOR,
        code = const USER_CODE_SELECTOR,
        flags = const FLAGS,
        return_to_user = sym exceptions::return_to_user,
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
        "mov rsp, [rdi]",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rbx",
        "pop rbp",
        "ret",
    )
}

//! Prove con più thread nello stesso processo.

use core::arch::asm;
use core::hint::spin_loop;
use core::mem::ManuallyDrop;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::thread::{self, Thread};
use nova_rt::{Call, CallError};

use crate::ipc::{expect, ok, raw};
use crate::{NOT_STOPPED, PAGE, map, read, write};

const LIMIT: Option<Duration> = Some(Duration::from_secs(50));
const COUNT: usize = 6;
const ROUNDS: u64 = 100;
/// Limite del kernel, compreso il primo thread.
const MAX_THREADS: usize = 32;
/// Stack più grande che si può chiedere: più pagine di quelle del processo.
const MAX_STACK_PAGES: u32 = 2048;

/// Modi di terminare, scelti dal kernel per [`end`].
const EXIT: u64 = 0;
const FAULT: u64 = 1;
const STACK: u64 = 2;
const UNMAP: u64 = 3;
const LAST: u64 = 4;
const LARGE_STACK: u64 = 5;
// Con ogni altro valore attende di essere fermato.

fn start(entry: extern "C" fn(usize) -> !, argument: usize) -> Thread {
    // SAFETY: le prove passano numeri o indirizzi di dati statici.
    ok(unsafe { Thread::start(0, entry, argument) })
}

fn finish() -> ! {
    // SAFETY: le prove non condividono dati sullo stack di un thread che finisce.
    unsafe { thread::exit() }
}

fn join(thread: &Thread) {
    ok(wait(&[&thread.0], LIMIT));
}

/// Accesso esclusivo con attesa nel kernel: 0 libero, 1 in uso, 2 in uso con altri in attesa.
struct Mutex(AtomicU32);

impl Mutex {
    fn lock(&self) {
        if self.0.swap(1, Ordering::Acquire) == 0 {
            return;
        }
        while self.0.swap(2, Ordering::Acquire) != 0 {
            ok(thread::wait(&self.0, 2, LIMIT));
        }
    }

    fn unlock(&self) {
        if self.0.swap(0, Ordering::Release) == 2 {
            thread::wake(&self.0);
        }
    }
}

static MUTEX: Mutex = Mutex(AtomicU32::new(0));
static TOTAL: AtomicU64 = AtomicU64::new(0);
static LOCALS: [AtomicUsize; COUNT] = [const { AtomicUsize::new(0) }; COUNT];

fn thread_value() -> usize {
    let value: usize;
    // SAFETY: legge il dato indicato da `set_pointer`.
    unsafe { asm!("mov {}, fs:[0]", out(reg) value, options(nostack, readonly)) };
    value
}

extern "C" fn count(index: usize) -> ! {
    LOCALS[index].store(index + 100, Ordering::Relaxed);
    // SAFETY: indica un dato statico, letto solo da `thread_value`.
    ok(unsafe { thread::set_pointer(LOCALS[index].as_ptr().cast()) });
    for round in 0..ROUNDS {
        MUTEX.lock();
        // Non è un'operazione unica: senza accesso esclusivo si perderebbero incrementi.
        let value = TOTAL.load(Ordering::Relaxed);
        if round % 16 == 0 {
            nova_rt::yield_now();
        }
        TOTAL.store(value + 1, Ordering::Relaxed);
        MUTEX.unlock();
        // Ogni thread ritrova i propri dati, su qualunque processore.
        assert!(thread_value() == index + 100, "dati di un altro thread");
        // La memoria cambia mentre gli altri lavorano.
        let page = map();
        write(page.as_ptr().addr(), index as u8);
        assert!(read(page.as_ptr().addr()) == index as u8, "pagina di altri");
        // SAFETY: la pagina non viene più usata.
        ok(unsafe { nova_rt::unmap(page, PAGE) });
    }
    finish()
}

pub(crate) fn use_threads() {
    let threads: [Thread; COUNT] = core::array::from_fn(|index| start(count, index));
    threads.iter().for_each(join);
    let total = TOTAL.load(Ordering::Relaxed);
    assert!(total == COUNT as u64 * ROUNDS, "incrementi persi");
    drop(threads);
    let _ = nova_rt::log("Thread coordinati");

    share_channel();
    reach_limit();
    wait_for_values();
    wake_only_some();
    refuse_bad_requests();
    use_large_stacks();
}

/// Uno stack occupa solo le pagine usate, che tornano libere con il thread.
fn use_large_stacks() {
    const USED: usize = 100;
    extern "C" fn descend(_: usize) -> ! {
        let local = 0_u8;
        let top = (&raw const local).addr() & !(PAGE - 1);
        // La prima pagina non ancora occupata la usa il kernel, che la trova azzerata.
        let far = top - 200 * PAGE;
        let logged = raw(Call::Log, [far as u64, 1, 0]);
        expect(logged, CallError::Argument);
        for page in 1..=USED {
            let address = top - page * PAGE;
            assert!(read(address) == 0, "stack di un altro thread");
            write(address, 0xa5);
        }
        finish()
    }
    // Tutti insieme non starebbero nel processo, e nemmeno uno per intero.
    for _ in 0..10 {
        // SAFETY: il thread non usa l'argomento.
        let start = || ok(unsafe { Thread::start(MAX_STACK_PAGES, descend, 0) });
        let threads = [start(), start()];
        threads.iter().for_each(join);
    }
}

/// Più thread inviano nello stesso canale, molto più di quanto la sua coda contenga.
fn share_channel() {
    const MESSAGES: usize = 16;
    static SENDER: AtomicU64 = AtomicU64::new(0);
    extern "C" fn send(index: usize) -> ! {
        let Some(handle) = Handle::from_raw(SENDER.load(Ordering::Relaxed)) else {
            panic!("canale assente");
        };
        // Lo chiude chi lo ha creato.
        let channel = ManuallyDrop::new(Channel(handle));
        for _ in 0..MESSAGES {
            let mut message = Message {
                kind: index as u32,
                ..Message::default()
            };
            ok(channel.send(&mut message, LIMIT));
        }
        finish()
    }

    let [near, far] = ok(Channel::pair());
    SENDER.store(far.0.raw(), Ordering::Relaxed);
    let threads: [Thread; COUNT] = core::array::from_fn(|index| start(send, index));
    let mut received = [0; COUNT];
    for _ in 0..COUNT * MESSAGES {
        received[ok(near.receive(&mut [], LIMIT)).kind as usize] += 1;
    }
    threads.iter().for_each(join);
    assert!(received == [MESSAGES; COUNT], "messaggi persi");
}

/// I thread finiti liberano posto, stack e handle.
fn reach_limit() {
    extern "C" fn stay(_: usize) -> ! {
        while !RELEASED.load(Ordering::Acquire) {
            // Risvegli frequenti di tutti i thread rallentano molto le macchine emulate.
            let _ = nova_rt::sleep(Duration::from_millis(20));
        }
        finish()
    }
    extern "C" fn leave(_: usize) -> ! {
        finish()
    }
    static RELEASED: AtomicBool = AtomicBool::new(false);

    let threads: [Thread; MAX_THREADS - 1] = core::array::from_fn(|_| start(stay, 0));
    // SAFETY: il thread non parte, o termina subito.
    let one_more = unsafe { Thread::start(0, leave, 0) };
    expect(one_more, CallError::Memory);
    RELEASED.store(true, Ordering::Release);
    threads.iter().for_each(join);
    drop(threads);
    for _ in 0..100 {
        join(&start(leave, 0));
    }
}

fn wait_for_values() {
    static VALUE: AtomicU32 = AtomicU32::new(5);
    extern "C" fn change(_: usize) -> ! {
        ok(nova_rt::sleep(Duration::from_millis(20)));
        VALUE.store(6, Ordering::SeqCst);
        thread::wake(&VALUE);
        finish()
    }
    // Un valore già diverso non fa attendere.
    ok(thread::wait(&VALUE, 4, None));
    let started = nova_rt::now();
    let pause = Duration::from_millis(5);
    expect(thread::wait(&VALUE, 5, Some(pause)), CallError::TimedOut);
    assert!(nova_rt::now() - started >= pause, "attesa troppo breve");
    let changer = start(change, 0);
    while VALUE.load(Ordering::SeqCst) == 5 {
        ok(thread::wait(&VALUE, 5, LIMIT));
    }
    join(&changer);
}

/// Un risveglio riguarda solo chi attende lo stesso indirizzo, e al massimo il numero indicato.
fn wake_only_some() {
    const THREADS: u32 = 4;
    /// Il kernel divide le attese in gruppi: qui ci sono tutti.
    static VALUES: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
    static READY: AtomicU32 = AtomicU32::new(0);
    static WOKEN: AtomicU32 = AtomicU32::new(0);
    extern "C" fn attend(_: usize) -> ! {
        READY.fetch_add(1, Ordering::SeqCst);
        ok(thread::wait(&VALUES[0], 0, LIMIT));
        WOKEN.fetch_add(1, Ordering::SeqCst);
        finish()
    }
    let pause = || ok(nova_rt::sleep(Duration::from_millis(50)));
    let threads = [(); THREADS as usize].map(|()| start(attend, 0));
    while READY.load(Ordering::SeqCst) < THREADS {
        pause();
    }
    pause();
    VALUES[1..].iter().for_each(thread::wake);
    pause();
    assert_eq!(
        WOKEN.load(Ordering::SeqCst),
        0,
        "risveglio di un altro indirizzo"
    );
    thread::wake_one(&VALUES[0]);
    while WOKEN.load(Ordering::SeqCst) == 0 {
        pause();
    }
    pause();
    assert_eq!(
        WOKEN.load(Ordering::SeqCst),
        1,
        "un solo risveglio richiesto"
    );
    VALUES[0].store(1, Ordering::SeqCst);
    thread::wake(&VALUES[0]);
    threads.iter().for_each(join);
}

fn refuse_bad_requests() {
    static VALUE: AtomicU32 = AtomicU32::new(0);
    const OUTSIDE: [u64; 4] = [0x7fff_ffff_f000, 1 << 47, u64::MAX - 0xfff, u64::MAX - 7];
    let page = map().as_ptr().addr() as u64;
    let own = VALUE.as_ptr().addr() as u64;
    for address in OUTSIDE {
        expect(raw(Call::CreateThread, [address, 0, 0]), CallError::Address);
        expect(
            raw(Call::SetThreadPointer, [address, 0, 0]),
            CallError::Address,
        );
        let result = raw(Call::WaitAddress, [address & !3, 0, 0]);
        expect(result, CallError::Address);
        // Nessuno attende lì: non succede nulla.
        ok(raw(Call::WakeAddress, [address, 0, 0]));
    }
    expect(raw(Call::WaitAddress, [own + 1, 0, 0]), CallError::Address);
    expect(
        raw(Call::WaitAddress, [own, 1 << 32, 0]),
        CallError::Argument,
    );
    for (words, error) in [
        ([0, page, 0, 0], CallError::Version),
        ([2, page, 0, 0], CallError::Version),
        ([1 | 2049 << 32, page, 0, 0], CallError::Argument),
        ([1, OUTSIDE[0], 0, 0], CallError::Address),
        ([1, OUTSIDE[1], 0, 0], CallError::Address),
        ([1, OUTSIDE[2], 0, 0], CallError::Address),
    ] {
        let address = words.as_ptr().addr() as u64;
        expect(raw(Call::CreateThread, [address, 0, 0]), error);
    }

    // Lo stack di un thread si toglie solo con il thread.
    static ADDRESS: AtomicU64 = AtomicU64::new(0);
    extern "C" fn keep_stack(_: usize) -> ! {
        let local = 0_u8;
        let own_page = (&raw const local).addr() as u64 & !(PAGE as u64 - 1);
        for address in [own_page, own_page - PAGE as u64] {
            let result = raw(Call::Unmap, [address, PAGE as u64, 0]);
            expect(result, CallError::Address);
        }
        ADDRESS.store(own_page, Ordering::Relaxed);
        finish()
    }
    join(&start(keep_stack, 0));
    let freed = ADDRESS.load(Ordering::Relaxed);
    let result = raw(Call::Log, [freed, 8, 0]);
    expect(result, CallError::Address);
}

/// Termina il processo mentre un thread lavora, uno attende un valore e uno dorme.
pub(crate) fn end(manner: u64) -> ! {
    static VALUE: AtomicU32 = AtomicU32::new(0);
    static SHARED_PAGE: AtomicUsize = AtomicUsize::new(0);
    static SEEN: AtomicBool = AtomicBool::new(false);
    static REMOVED: AtomicBool = AtomicBool::new(false);
    extern "C" fn spin(_: usize) -> ! {
        loop {
            spin_loop();
        }
    }
    extern "C" fn wait_forever(_: usize) -> ! {
        loop {
            let _ = thread::wait(&VALUE, 0, None);
        }
    }
    extern "C" fn sleep_forever(_: usize) -> ! {
        loop {
            let _ = nova_rt::sleep(Duration::MAX);
        }
    }
    extern "C" fn fail(manner: usize) -> ! {
        match manner as u64 {
            EXIT => nova_rt::exit(7),
            FAULT => write(8, 1),
            STACK | LARGE_STACK => {
                crate::overflow(0);
            }
            _ => {
                // Continua a leggere finché un altro thread non toglie la pagina: da quel momento
                // nessuna lettura deve più riuscire.
                let page = SHARED_PAGE.load(Ordering::Relaxed);
                loop {
                    let removed = REMOVED.load(Ordering::Acquire);
                    read(page);
                    if removed {
                        nova_rt::exit(NOT_STOPPED);
                    }
                    SEEN.store(true, Ordering::Release);
                }
            }
        }
        finish()
    }
    extern "C" fn leave_last(_: usize) -> ! {
        ok(nova_rt::sleep(Duration::from_millis(30)));
        finish()
    }

    if manner == LAST {
        start(leave_last, 0);
        // Il programma continua finché resta un thread.
        finish();
    }
    for entry in [spin, wait_forever, sleep_forever] {
        start(entry, 0);
    }
    ok(nova_rt::sleep(Duration::from_millis(5)));
    if manner == LARGE_STACK {
        // Finisce prima la memoria del processo che lo stack.
        // SAFETY: il thread usa solo un numero.
        ok(unsafe { Thread::start(MAX_STACK_PAGES, fail, manner as usize) });
    }
    if manner <= UNMAP {
        let page = map();
        SHARED_PAGE.store(page.as_ptr().addr(), Ordering::Relaxed);
        start(fail, manner as usize);
        if manner == UNMAP {
            while !SEEN.load(Ordering::Acquire) {
                nova_rt::yield_now();
            }
            // SAFETY: chi la legge ancora deve ricevere un errore: è ciò che si prova.
            ok(unsafe { nova_rt::unmap(page, PAGE) });
            REMOVED.store(true, Ordering::Release);
        }
    }
    sleep_forever(0)
}

/// Occupa il processore con il numero di thread indicato, senza fine.
pub(crate) fn spin(count: u64) -> ! {
    extern "C" fn work(_: usize) -> ! {
        loop {
            spin_loop();
        }
    }
    for _ in 1..count {
        start(work, 0);
    }
    work(0)
}

/// Avvia thread che attendono la fine del programma, finché il kernel lo consente, e li conta.
pub(crate) fn start_all() -> usize {
    extern "C" fn sleep_forever(_: usize) -> ! {
        loop {
            let _ = nova_rt::sleep(Duration::MAX);
        }
    }
    // SAFETY: il thread non usa l'argomento.
    let start = || unsafe { Thread::start(0, sleep_forever, 0) };
    core::iter::from_fn(|| start().ok()).count()
}

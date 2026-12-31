//! Zone grandi che più thread cambiano insieme. Il kernel ci lavora una parte alla volta: nessuno deve vederne una a metà,
//! né riusare memoria che un altro processore può ancora raggiungere.

use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use nova_rt::ipc::wait;
use nova_rt::pipe::{self, Reader, Writer};
use nova_rt::placed::{SharedPages, place, protect, remove};
use nova_rt::thread::{self, Thread};
use nova_rt::{CallError, map, unmap};

use crate::PAGE;
use crate::ipc::ok;
use crate::placed::{READ, WRITE};

/// Più parti di quelle in cui il kernel divide il lavoro, l'ultima più corta.
const PAGES: usize = 200;
const LENGTH: usize = PAGES * PAGE;
/// Zona che i thread si contendono.
const DISPUTED: usize = 5 << 30;
/// Zona in cui compare e scompare sempre la stessa memoria condivisa.
const SHARED: usize = 6 << 30;
const ROUNDS: usize = 60;
const MAPPED_PAGES: usize = 70;
/// Primo numero della memoria condivisa, diverso in ogni pagina.
const MARK: u64 = 0x5a5a_0000;

static STOPPED: AtomicBool = AtomicBool::new(false);
static CHANGES: AtomicU32 = AtomicU32::new(0);

/// Scrive un numero diverso in ogni pagina, dopo aver controllato quello che c'è.
///
/// # Safety
///
/// Le pagine devono esistere ed essere scrivibili, e nessun altro le deve usare.
unsafe fn exchange(start: usize, pages: usize, old: impl Fn(u64) -> u64, new: impl Fn(u64) -> u64) {
    for page in 0..pages {
        let target = ptr::with_exposed_provenance_mut::<u64>(start + page * PAGE);
        // SAFETY: garantito da chi chiama.
        unsafe {
            assert!(target.read_volatile() == old(page as u64), "memoria errata");
            target.write_volatile(new(page as u64));
        }
    }
}

const fn mark(page: u64) -> u64 {
    MARK + page
}

/// Memoria condivisa con un numero diverso in ogni pagina.
pub(crate) fn marked_pages() -> SharedPages {
    let pages = ok(SharedPages::new());
    ok(pages.place(0, SHARED, LENGTH, WRITE));
    // SAFETY: la memoria è appena stata aggiunta, e la usa solo questa funzione.
    unsafe {
        exchange(SHARED, PAGES, |_| 0, mark);
        ok(remove(SHARED, LENGTH));
    }
    pages
}

/// Legge un numero tramite il kernel, che per la memoria assente dà un errore invece di fermare il programma.
fn look(address: usize, (reader, writer): &(Reader, Writer)) -> Option<u64> {
    let mut value = [0; 8];
    // SAFETY: il riferimento serve solo al kernel, che controlla ogni pagina.
    let source = unsafe { &*ptr::with_exposed_provenance::<[u8; 8]>(address) };
    match writer.write(source) {
        Err(CallError::Address) => return None,
        result => assert!(result == Ok(8), "scrittura non riuscita"),
    }
    assert!(reader.read(&mut value) == Ok(8), "lettura non riuscita");
    Some(u64::from_le_bytes(value))
}

/// Aggiunge e toglie la memoria condivisa finché serve. L'argomento indica un [`SharedPages`].
pub(crate) extern "C" fn keep_changing(pages: usize) -> ! {
    // SAFETY: chi avvia questo thread ne attende la fine prima di eliminare il valore.
    let pages = unsafe { &*ptr::with_exposed_provenance::<SharedPages>(pages) };
    while !STOPPED.load(Ordering::Relaxed) {
        ok(pages.place(0, SHARED, LENGTH, READ));
        // SAFETY: gli altri leggono questa memoria solo tramite il kernel.
        ok(unsafe { remove(SHARED, LENGTH) });
    }
    // SAFETY: nessuno usa dati di questo stack.
    unsafe { thread::exit() }
}

/// Esegue `action` mentre un altro thread aggiunge e toglie la memoria condivisa.
pub(crate) fn while_changing(action: impl FnOnce()) {
    let pages = marked_pages();
    STOPPED.store(false, Ordering::Relaxed);
    // SAFETY: `pages` esiste fino alla fine del thread, che si attende qui sotto.
    let changing =
        ok(unsafe { Thread::start(0, keep_changing, ptr::from_ref(&pages).expose_provenance()) });
    action();
    STOPPED.store(true, Ordering::Relaxed);
    ok(wait(&[&changing.0], None));
}

/// In una copia di questo processo la memoria condivisa c'è tutta o manca tutta.
pub(crate) fn check_whole() {
    let pipe = ok(pipe::create());
    let is_present = look(SHARED, &pipe).is_some();
    for page in 0..PAGES {
        let expected = is_present.then_some(mark(page as u64));
        let value = look(SHARED + page * PAGE, &pipe);
        assert!(value == expected, "zona copiata a metà");
    }
}

/// Chi trova la zona libera la usa da solo, dall'inizio alla fine.
extern "C" fn dispute(pages: usize) -> ! {
    // SAFETY: come in `keep_changing`.
    let pages = unsafe { &*ptr::with_exposed_provenance::<SharedPages>(pages) };
    let mut done = 0;
    while done < ROUNDS {
        // Le tre zone hanno in comune almeno una pagina: riesce una richiesta alla volta.
        let result = match done % 3 {
            0 => place(DISPUTED, LENGTH, WRITE),
            1 => pages.place(0, DISPUTED, LENGTH, WRITE),
            _ => place(DISPUTED + LENGTH - PAGE, 2 * PAGE, WRITE),
        };
        match result {
            Ok(()) => {}
            Err(CallError::Address) => {
                core::hint::spin_loop();
                continue;
            }
            Err(error) => panic!("zona non aggiunta: {error:?}"),
        }
        let owner = u64::from(CHANGES.fetch_add(1, Ordering::Relaxed) + 1) << 32;
        let own = |page| owner + page;
        // SAFETY: la zona è di questo thread finché non la toglie.
        unsafe {
            match done % 3 {
                0 => {
                    exchange(DISPUTED, PAGES, |_| 0, own);
                    ok(protect(DISPUTED, LENGTH, READ));
                    ok(protect(DISPUTED, LENGTH, WRITE));
                    exchange(DISPUTED, PAGES, own, |_| owner);
                    ok(remove(DISPUTED, LENGTH));
                }
                1 => {
                    exchange(DISPUTED, PAGES, mark, mark);
                    ok(remove(DISPUTED, LENGTH));
                }
                _ => {
                    exchange(DISPUTED + LENGTH - PAGE, 2, |_| 0, own);
                    exchange(DISPUTED + LENGTH - PAGE, 2, own, |_| owner);
                    ok(remove(DISPUTED + LENGTH - PAGE, 2 * PAGE));
                }
            }
        }
        done += 1;
    }
    // SAFETY: nessuno usa dati di questo stack.
    unsafe { thread::exit() }
}

/// Chiede e restituisce memoria: riceve spesso pagine appena tolte da un'altra zona.
extern "C" fn keep_mapping(number: usize) -> ! {
    let own = |page| ((number as u64) << 32) + page;
    while !STOPPED.load(Ordering::Relaxed) {
        let start = ok(map(MAPPED_PAGES * PAGE));
        let address = start.as_ptr().expose_provenance();
        // SAFETY: la memoria è appena stata aggiunta e la usa solo questo thread.
        unsafe {
            exchange(address, MAPPED_PAGES, |_| 0, own);
            exchange(address, MAPPED_PAGES, own, |_| u64::MAX);
            ok(unmap(start, MAPPED_PAGES * PAGE));
        }
    }
    // SAFETY: nessuno usa dati di questo stack.
    unsafe { thread::exit() }
}

/// Più thread cambiano insieme le stesse zone.
pub(crate) fn change_together() {
    let disputed = marked_pages();
    while_changing(|| {
        let argument = ptr::from_ref(&disputed).expose_provenance();
        // SAFETY: `disputed` esiste fino alla fine dei thread, che si attende qui sotto.
        let disputing = [(); 3].map(|()| ok(unsafe { Thread::start(0, dispute, argument) }));
        // SAFETY: il thread usa solo memoria propria.
        let mapping = [1, 2].map(|number| ok(unsafe { Thread::start(0, keep_mapping, number) }));
        let pipe = ok(pipe::create());
        // La memoria condivisa deve comparire con il suo contenuto, mai azzerata, nemmeno mentre la si aggiunge.
        let mut seen = 0;
        let mut page = 0;
        while seen < 200 || CHANGES.load(Ordering::Relaxed) < 3 * ROUNDS as u32 {
            page = (page + 37) % PAGES;
            if let Some(value) = look(SHARED + page * PAGE, &pipe) {
                assert!(value == mark(page as u64), "memoria condivisa errata");
                seen += 1;
            }
        }
        for thread in &disputing {
            ok(wait(&[&thread.0], None));
        }
        STOPPED.store(true, Ordering::Relaxed);
        for thread in &mapping {
            ok(wait(&[&thread.0], None));
        }
    });
}

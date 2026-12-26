//! Avvio e uso degli altri processori.
//!
//! In questa fase ogni processore, dopo il primo, attende un lavoro alla volta. Lo scheduler
//! sostituirà questo meccanismo.

use alloc::boxed::Box;
use core::mem;
use core::sync::atomic::{AtomicU8, Ordering};
use core::time::Duration;

use nova_boot_protocol::BootInfo;
use nova_hal::{Access, Lock, MAX_PROCESSORS, ProcessorTables};

use crate::acpi::AcpiTables;
use crate::deferred::Work;
use crate::memory::{self, Pages};
use crate::time;

const STACK_SIZE: u64 = 64 * 1024;
/// Attesa dopo il ritorno allo stato iniziale e prima di ripetere il messaggio di avvio, indicate
/// dai produttori dei processori.
const RESET_DELAY: Duration = Duration::from_millis(10);
const RETRY_DELAY: Duration = Duration::from_micros(200);
const START_TIMEOUT: Duration = Duration::from_millis(500);

/// Lavoro assegnato a ogni processore.
static ASSIGNED: [Lock<Option<Work>>; MAX_PROCESSORS] = [const { Lock::new(None) }; MAX_PROCESSORS];

/// Stato condiviso con un processore in avvio.
struct Startup {
    index: usize,
    tables: *mut ProcessorTables,
    state: AtomicU8,
}

const STARTING: u8 = 0;
const STARTED: u8 = 1;
/// Il processore è pronto a ricevere lavori.
const READY: u8 = 2;
/// Tempo scaduto: se il processore parte in ritardo, deve fermarsi.
const ABANDONED: u8 = 3;

/// Avvia tutti i processori elencati dal firmware. Uno che non parte viene segnalato e ignorato.
pub(crate) fn start(info: &BootInfo<'_>, tables: &AcpiTables<'_>) {
    let total = tables
        .processors
        .as_ref()
        .map_or(1, |list| list.iter().count());
    if total > 1 {
        match memory::low_page(info) {
            Some(page) => {
                let result = memory::with_startup_page(page, |writable| {
                    start_all(tables, page, writable);
                });
                if let Err(error) = result {
                    println!("Altri processori non avviati: {error:?}");
                }
            }
            None => println!("Altri processori non avviati: manca memoria sotto il primo MiB"),
        }
    }
    println!(
        "Processori: {total}, in uso {}",
        nova_hal::online_processors()
    );
}

fn start_all(tables: &AcpiTables<'_>, page: u64, writable: *mut u8) {
    let current = u32::from(nova_hal::controller_id());
    let others = tables
        .processors
        .iter()
        .flat_map(|list| list.iter())
        .filter(|id| *id != current);
    let mut index = 1;
    for id in others {
        // Il valore 255 indica tutti i processori insieme, quindi non è un identificativo.
        let Some(controller) = u8::try_from(id).ok().filter(|id| *id != u8::MAX) else {
            println!("Processore {id} ignorato: identificativo non previsto");
            continue;
        };
        if index == MAX_PROCESSORS {
            println!("Processori oltre il numero {MAX_PROCESSORS} ignorati");
            return;
        }
        match start_one(controller, index, page, writable) {
            Ok(()) => index += 1,
            Err(reason) => println!("Processore {controller} non avviato: {reason}"),
        }
    }
}

fn start_one(
    controller: u8,
    index: usize,
    page: u64,
    writable: *mut u8,
) -> Result<(), &'static str> {
    let stack = Pages::new(STACK_SIZE, Access::READ_WRITE).map_err(|_| "memoria insufficiente")?;
    let stack_top = stack.start() + STACK_SIZE;
    // SAFETY: per queste tabelle un contenuto nullo è valido.
    let tables = unsafe { Box::<ProcessorTables>::new_zeroed().assume_init() };
    let startup: &'static Startup = Box::leak(Box::new(Startup {
        index,
        tables: Box::into_raw(tables),
        state: AtomicU8::new(STARTING),
    }));
    // Stack e tabelle non si restituiscono mai: anche un processore in ritardo può usarli.
    mem::forget(stack);

    // SAFETY: `page` viene da `low_page`, è mappata in esecuzione da `with_startup_page` e
    // `writable` indica la stessa memoria. Il processore precedente ha già lasciato la pagina o è
    // stato riportato allo stato iniziale. Lo stack è nuovo.
    unsafe {
        nova_hal::write_startup_page(
            page,
            writable,
            stack_top,
            (&raw const *startup).addr(),
            enter,
        )
    }
    .map_err(|_| "pagina o tabelle oltre i limiti del codice di avvio")?;

    let started = || startup.state.load(Ordering::Acquire) != STARTING;
    // SAFETY: il processore non esegue ancora codice del kernel e la pagina è pronta.
    unsafe {
        nova_hal::reset_processor(controller);
        wait(RESET_DELAY, || false);
        nova_hal::start_processor(controller, page);
        if !wait(RETRY_DELAY, started) {
            nova_hal::start_processor(controller, page);
        }
    }
    wait(START_TIMEOUT, started);
    let abandoned =
        startup
            .state
            .compare_exchange(STARTING, ABANDONED, Ordering::AcqRel, Ordering::Acquire);
    if abandoned.is_ok() {
        // SAFETY: il processore non ha superato il controllo in `enter`, quindi non usa dati
        // condivisi.
        unsafe { nova_hal::reset_processor(controller) };
        return Err("nessuna risposta");
    }
    // Il codice del kernel è già in esecuzione: da qui un errore produce un panic.
    while startup.state.load(Ordering::Acquire) != READY {
        core::hint::spin_loop();
    }
    Ok(())
}

/// Attende che la condizione sia vera, al massimo per il tempo indicato.
fn wait(limit: Duration, condition: impl Fn() -> bool) -> bool {
    let end = time::now() + limit;
    loop {
        if condition() {
            return true;
        }
        if time::now() >= end {
            return false;
        }
        core::hint::spin_loop();
    }
}

/// Primo codice Rust di ogni processore dopo il primo.
extern "C" fn enter(argument: usize) -> ! {
    // SAFETY: `start_one` passa un riferimento che resta valido per sempre.
    let startup = unsafe { &*(argument as *const Startup) };
    let result =
        startup
            .state
            .compare_exchange(STARTING, STARTED, Ordering::AcqRel, Ordering::Acquire);
    if result.is_err() {
        nova_hal::halt();
    }
    // SAFETY: prima chiamata su questo processore, che ha tabelle e numero propri. Gli interrupt
    // sono disabilitati dal codice di avvio e il primo processore li ha già configurati.
    unsafe { nova_hal::init_processor(startup.tables, startup.index) };
    startup.state.store(READY, Ordering::Release);
    run_assigned(startup.index)
}

fn run_assigned(index: usize) -> ! {
    loop {
        // Con gli interrupt disabilitati nessun risveglio può andare perso prima dell'attesa.
        let _ = nova_hal::disable_interrupts();
        let work = ASSIGNED[index].lock().take();
        match work {
            Some(Work { run, argument }) => {
                nova_hal::enable_interrupts();
                run(argument);
            }
            None => nova_hal::wait_for_interrupt(),
        }
    }
}

/// Affida un lavoro a un processore diverso dal primo. Restituisce falso se non è attivo o ne ha
/// già uno in attesa.
pub(crate) fn assign(index: usize, work: Work) -> bool {
    if !(1..nova_hal::online_processors()).contains(&index) {
        return false;
    }
    let mut assigned = ASSIGNED[index].lock();
    if assigned.is_some() {
        return false;
    }
    *assigned = Some(work);
    drop(assigned);
    nova_hal::wake_processor(index);
    true
}

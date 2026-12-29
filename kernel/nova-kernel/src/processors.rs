//! Avvio degli altri processori.

use alloc::boxed::Box;
use core::mem;
use core::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};
use core::time::Duration;

use nova_boot_protocol::BootInfo;
use nova_hal::{Access, ControllerId, MAX_PROCESSORS, ProcessorTables};
use nova_scheduler::Place;

use crate::acpi::AcpiTables;
use crate::memory::{self, Pages};
use crate::{threads, time};

const STACK_SIZE: u64 = 64 * 1024;
/// Attesa dopo il ritorno allo stato iniziale e prima di ripetere il messaggio di avvio, indicate
/// dai produttori dei processori.
const RESET_DELAY: Duration = Duration::from_millis(10);
const RETRY_DELAY: Duration = Duration::from_micros(200);
const START_TIMEOUT: Duration = Duration::from_millis(500);

/// Nodo di ogni processore.
static NODES: [AtomicU32; MAX_PROCESSORS] = [const { AtomicU32::new(0) }; MAX_PROCESSORS];

/// Nodo del processore corrente. Zero finché non è noto.
pub(crate) fn current_node() -> u32 {
    NODES[nova_hal::processor_index()].load(Ordering::Relaxed)
}

/// Stato condiviso con un processore in avvio.
struct Startup {
    index: usize,
    tables: *mut ProcessorTables,
    /// Gruppo di processori e memoria vicini a cui appartiene, secondo il firmware.
    node: u32,
    state: AtomicU8,
    /// Contatore del processore, letto tra due letture del primo.
    cycles: AtomicU64,
}

const STARTING: u8 = 0;
const STARTED: u8 = 1;
/// Il processore è pronto a eseguire thread.
const READY: u8 = 2;
/// Il primo processore ha letto il proprio contatore e aspetta il numero dell'altro.
const ASKED: u8 = 4;
/// Tempo scaduto: se il processore parte in ritardo, deve fermarsi.
const ABANDONED: u8 = 3;

/// Avvia tutti i processori elencati dal firmware. Uno che non parte viene segnalato e ignorato.
/// Restituisce la posizione del processore corrente.
pub(crate) fn start(info: &BootInfo<'_>, tables: &AcpiTables<'_>) -> Place {
    let total = tables
        .processors
        .as_ref()
        .map_or(1, |list| list.iter().count());
    if total > 1 {
        match memory::startup_page(info) {
            Some(page) => {
                let result = memory::with_startup_page(page, |writable| {
                    start_all(tables, page, writable);
                });
                if let Err(error) = result {
                    println!("Altri processori non avviati: {error:?}");
                }
            }
            None => {
                println!("Altri processori non avviati: manca una pagina per il codice di avvio")
            }
        }
    }
    println!(
        "Processori: {total}, in uso {}",
        nova_hal::online_processors()
    );
    let node = node(tables, nova_hal::controller_id().get());
    NODES[nova_hal::processor_index()].store(node, Ordering::Relaxed);
    place(node)
}

fn node(tables: &AcpiTables<'_>, controller: u32) -> u32 {
    let node = tables.nodes.and_then(|nodes| nodes.node_of(controller));
    node.unwrap_or(0)
}

/// Posizione del processore corrente, che appartiene al nodo indicato.
fn place(node: u32) -> Place {
    let topology = nova_hal::topology();
    Place {
        core: topology.core,
        cache: topology.cache,
        node,
        is_efficient: topology.is_efficient,
    }
}

fn start_all(tables: &AcpiTables<'_>, page: u64, writable: *mut u8) {
    let current = nova_hal::controller_id().get();
    let others = tables
        .processors
        .iter()
        .flat_map(|list| list.iter())
        .filter(|id| *id != current);
    let mut index = 1;
    for id in others {
        let Some(controller) = ControllerId::new(id) else {
            println!("Processore {id} ignorato: identificativo non previsto");
            continue;
        };
        if index == MAX_PROCESSORS {
            println!("Processori oltre il numero {MAX_PROCESSORS} ignorati");
            return;
        }
        match start_one(controller, index, node(tables, id), page, writable) {
            Ok(()) => index += 1,
            Err(reason) => println!("Processore {id} non avviato: {reason}"),
        }
    }
}

fn start_one(
    controller: ControllerId,
    index: usize,
    node: u32,
    page: u64,
    writable: *mut u8,
) -> Result<(), &'static str> {
    NODES[index].store(node, Ordering::Relaxed);
    let stack = Pages::new(STACK_SIZE, Access::READ_WRITE).map_err(|_| "memoria insufficiente")?;
    let stack_top = stack.start() + STACK_SIZE;
    // SAFETY: per queste tabelle un contenuto nullo è valido.
    let tables = unsafe { Box::<ProcessorTables>::new_zeroed().assume_init() };
    let startup: &'static Startup = Box::leak(Box::new(Startup {
        index,
        tables: Box::into_raw(tables),
        node,
        state: AtomicU8::new(STARTING),
        cycles: AtomicU64::new(0),
    }));
    // Stack e tabelle non si restituiscono mai: anche un processore in ritardo può usarli.
    mem::forget(stack);

    // SAFETY: `page` viene da `startup_page`, è mappata in esecuzione da `with_startup_page` e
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
    let before = nova_hal::ordered_cycles();
    startup.state.store(ASKED, Ordering::Release);
    while startup.state.load(Ordering::Acquire) != READY {
        core::hint::spin_loop();
    }
    let after = nova_hal::ordered_cycles();
    if !(before..=after).contains(&startup.cycles.load(Ordering::Relaxed)) {
        time::use_reference("i contatori dei processori non coincidono");
    }
    Ok(())
}

/// Riavvia un processore fermo dalla pagina `page`. Vero quando `is_ready` lo conferma.
///
/// # Safety
///
/// Il processore non deve eseguire codice che serve ancora, e la pagina deve essere pronta.
pub(crate) unsafe fn restart(
    controller: ControllerId,
    page: u64,
    is_ready: impl Fn() -> bool,
) -> bool {
    // SAFETY: garantito da chi chiama.
    unsafe {
        nova_hal::reset_processor(controller);
        wait(RESET_DELAY, || false);
        nova_hal::start_processor(controller, page);
        if !wait(RETRY_DELAY, &is_ready) {
            nova_hal::start_processor(controller, page);
        }
    }
    wait(START_TIMEOUT, is_ready)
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
    while startup.state.load(Ordering::Acquire) != ASKED {
        core::hint::spin_loop();
    }
    startup
        .cycles
        .store(nova_hal::ordered_cycles(), Ordering::Relaxed);
    startup.state.store(READY, Ordering::Release);
    threads::run_processor(place(startup.node))
}

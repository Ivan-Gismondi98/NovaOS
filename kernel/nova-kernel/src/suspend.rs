//! Sospensione del computer in memoria (ACPI S3) e ripresa.
//!
//! Va chiesta quando nessun programma usa un dispositivo. Un thread per processore ne salva il contesto e lo ferma; quello
//! del primo sospende il computer. Al risveglio il firmware riaccende solo il primo processore, che ripete la propria
//! preparazione, riavvia gli altri e fa riprendere ogni thread da dove si era fermato. I programmi non se ne accorgono.
//!
//! Gli invarianti sono in `docs/kernel/alimentazione.md`.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use core::time::Duration;

use nova_abi::CallError;
use nova_acpi::{EXTENDED_WAKE_ADDRESS, Sleep, WAKE_ADDRESS, WAKE_OPTIONS, WAKE_TABLE_SIZE};
use nova_hal::{Access, Cache, Context, Lock, MAX_PROCESSORS, PAGE_SIZE, SleepRegisters};
use nova_scheduler::{Affinity, Class};

use crate::device::Suspended;
use crate::memory::{self, Pages};
use crate::{console, processors, threads, time};

const STACK_SIZE: u64 = 64 * 1024;
/// Tempo concesso agli altri processori per fermarsi.
const PARK_TIME: Duration = Duration::from_secs(5);

/// Ciò che serve per sospendere, se il computer lo prevede.
struct Means {
    registers: SleepRegisters,
    /// Indirizzo virtuale della tabella in cui il firmware cerca il punto di ripresa.
    wake_table: u64,
    /// Pagina sotto il primo MiB per il codice di ripresa.
    page: u64,
}

static MEANS: Lock<Option<Means>> = Lock::new(None);

/// Prepara la sospensione. `page` viene da [`memory::low_page`].
pub(crate) fn init(sleep: Option<Sleep>, page: Option<u64>) {
    let means = sleep.zip(page).and_then(|(sleep, page)| {
        let first = sleep.wake_table & !(PAGE_SIZE - 1);
        let end = sleep.wake_table + WAKE_TABLE_SIZE as u64;
        let length = end.next_multiple_of(PAGE_SIZE) - first;
        let start = memory::map_outside(first, length, Cache::Normal).ok()?;
        let wake_table = start + (sleep.wake_table - first);
        // SAFETY: la memoria è mappata per sempre e, non essendo RAM del kernel, nessuno ne ha riferimenti.
        let table = unsafe { ptr::read_volatile(wake_table as *const [u8; WAKE_TABLE_SIZE]) };
        nova_acpi::is_wake_table(&table).then_some(Means {
            registers: SleepRegisters {
                ports: sleep.registers.ports,
                kinds: sleep.registers.kinds,
                enable: sleep.registers.enable,
                events: sleep.events,
            },
            wake_table,
            page,
        })
    });
    println!(
        "Sospensione in memoria: {}",
        if means.is_some() {
            "disponibile"
        } else {
            "assente"
        }
    );
    *MEANS.lock() = means;
}

impl Means {
    /// Indica al firmware da dove riprendere: la pagina di ripresa, oppure niente.
    ///
    /// Un computer reale riprende a 16 bit, come con gli altri sistemi: molti firmware provano solo quella forma. In una
    /// macchina virtuale si usa quella a 32 bit, perché l'emulazione di QEMU 8.2 non esegue il codice con cui OVMF
    /// passa a 16 bit.
    fn set_wake_address(&self, is_set: bool) {
        let (mut real, mut protected) = (0, 0);
        if is_set {
            if nova_hal::is_virtual_machine() {
                protected = nova_hal::protected_entry(self.page);
            } else {
                // `low_page` è sotto il primo MiB.
                real = self.page as u32;
            }
        }
        // SAFETY: `init` ha controllato la tabella, che contiene i tre campi, allineati.
        unsafe {
            let options = (self.wake_table + WAKE_OPTIONS as u64) as *mut u32;
            options.write_volatile(options.read_volatile() & !1);
            ((self.wake_table + EXTENDED_WAKE_ADDRESS as u64) as *mut u64)
                .write_volatile(protected);
            ((self.wake_table + WAKE_ADDRESS as u64) as *mut u32).write_volatile(real);
        }
    }
}

/// Un processore durante la sospensione.
struct Sleeper {
    index: usize,
    /// Thread da riprendere.
    thread: UnsafeCell<Context>,
    /// Contesto abbandonato, che nessuno riprende.
    abandoned: UnsafeCell<Context>,
    stack: Pages,
    registers: SleepRegisters,
    state: AtomicU8,
}

// SAFETY: i contesti si usano solo sul processore indicato da `index`, con gli interrupt disabilitati.
unsafe impl Sync for Sleeper {}

const AWAKE: u8 = 0;
/// Fermo, o in procinto di fermarsi: non esegue più thread.
const ASLEEP: u8 = 1;
/// Il primo processore è passato dal firmware.
const WOKEN: u8 = 2;

impl Sleeper {
    fn new(index: usize, registers: SleepRegisters) -> Result<&'static Self, CallError> {
        let stack = Pages::new(STACK_SIZE, Access::READ_WRITE).map_err(|_| CallError::Memory)?;
        Ok(Box::leak(Box::new(Self {
            index,
            thread: UnsafeCell::new(Context::EMPTY),
            abandoned: UnsafeCell::new(Context::EMPTY),
            stack,
            registers,
            state: AtomicU8::new(AWAKE),
        })))
    }

    fn stack_top(&self) -> u64 {
        self.stack.start() + STACK_SIZE
    }

    /// Lascia il thread corrente e continua da `entry` sullo stack separato. Ritorna con [`Self::return_to_thread`].
    fn leave_thread(&'static self, entry: extern "C" fn(usize) -> !) {
        assert!(
            nova_hal::processor_index() == self.index,
            "processore errato"
        );
        // SAFETY: lo stack è riservato a questo processore, con gli interrupt disabilitati. Il contesto salvato
        // si riprende solo con `return_to_thread`, sullo stesso processore.
        unsafe {
            let context = Context::new(self.stack_top(), entry, ptr::from_ref(self).addr());
            nova_hal::switch_context(self.thread.get(), &raw const context);
        }
    }

    /// Riprende il thread lasciato con [`Self::leave_thread`].
    fn return_to_thread(&self) -> ! {
        // SAFETY: come sopra. Lo stack separato non serve più.
        unsafe { nova_hal::switch_context(self.abandoned.get(), self.thread.get()) };
        unreachable!("contesto abbandonato e ripreso")
    }

    /// # Safety
    ///
    /// `argument` deve venire da un `Sleeper`, che non si elimina mentre un processore lo usa.
    unsafe fn from_argument(argument: usize) -> &'static Self {
        // SAFETY: garantito da chi chiama.
        unsafe { &*(argument as *const Self) }
    }
}

/// Vero se il computer prevede la sospensione.
pub(crate) fn is_available() -> bool {
    MEANS.lock().is_some()
}

/// Sospende il computer e ritorna dopo il risveglio.
///
/// Errore, senza conseguenze, se il computer non lo prevede, se un dispositivo è in uso o se manca la memoria.
pub(crate) fn suspend() -> Result<(), CallError> {
    let (registers, page) = match &*MEANS.lock() {
        Some(means) => (means.registers, means.page),
        None => return Err(CallError::Unavailable),
    };
    let devices = Suspended::new()?;
    let online = |index: &usize| nova_hal::is_online(*index);
    let sleepers = (0..MAX_PROCESSORS)
        .filter(online)
        .map(|index| Sleeper::new(index, registers))
        .collect::<Result<Vec<_>, _>>()?;
    let result = Arc::new(AtomicBool::new(false));
    let report = Arc::clone(&result);
    let main = threads::spawn(Class::Critical, Affinity(1), move || {
        let woken = run(&sleepers, page);
        report.store(woken, Ordering::Release);
        // I thread degli altri processori li hanno già lasciati.
        for sleeper in sleepers {
            // SAFETY: viene da `Box::leak`, e nessun processore lo usa più.
            drop(unsafe { Box::from_raw(ptr::from_ref(sleeper).cast_mut()) });
        }
    });
    main.map_err(|_| CallError::Memory)?.join();
    if !result.load(Ordering::Acquire) {
        return Err(CallError::Unavailable);
    }
    devices.restore();
    // tools/nova-dev cerca questa riga.
    println!("Computer risvegliato");
    Ok(())
}

/// Ferma gli altri processori, sospende il computer e li fa ripartire. Falso se il computer non si è sospeso.
fn run(sleepers: &[&'static Sleeper], page: u64) -> bool {
    let Some((first, others)) = sleepers.split_first() else {
        return false;
    };
    let others_done: Vec<_> = others
        .iter()
        .map(|sleeper| {
            let sleeper: &'static Sleeper = sleeper;
            threads::spawn(Class::Critical, Affinity(1 << sleeper.index), move || {
                let enabled = nova_hal::disable_interrupts();
                sleeper.leave_thread(stop);
                nova_hal::restore_interrupts(enabled);
            })
        })
        .collect();
    let is_stopped = |sleeper: &&&Sleeper| {
        sleeper.state.load(Ordering::Acquire) == ASLEEP && !nova_hal::is_online(sleeper.index)
    };
    let end = time::now() + PARK_TIME;
    let all_started = others_done.iter().all(Result::is_ok);
    while all_started && !others.iter().all(|sleeper| is_stopped(&sleeper)) {
        assert!(time::now() < end, "un processore non si ferma");
        core::hint::spin_loop();
    }
    let woken = all_started
        && memory::with_startup_page(page, |writable| sleep(first, page, writable))
            .unwrap_or(false);

    // Anche se il computer non si è sospeso: sono fermi.
    let stopped: Vec<_> = others.iter().filter(is_stopped).collect();
    if !stopped.is_empty() {
        let restarted = memory::with_startup_page(page, |writable| {
            for sleeper in &stopped {
                restart(sleeper, page, writable);
            }
        });
        assert!(restarted.is_ok(), "processori non riavviati: {restarted:?}");
    }
    for handle in others_done.into_iter().flatten() {
        handle.join();
    }
    woken
}

/// Sul processore da fermare, fuori dal suo thread.
extern "C" fn stop(argument: usize) -> ! {
    // SAFETY: l'argomento viene da `leave_thread`.
    let sleeper = unsafe { Sleeper::from_argument(argument) };
    sleeper.state.store(ASLEEP, Ordering::Release);
    // SAFETY: gli interrupt sono disabilitati. Il primo processore attende che questo non sia più attivo.
    unsafe { nova_hal::leave_processor() }
}

/// Riavvia un processore fermo e attende che abbia ripreso il suo thread.
fn restart(sleeper: &'static Sleeper, page: u64, writable: *mut u8) {
    let argument = ptr::from_ref(sleeper).addr();
    // SAFETY: la pagina è mappata da `with_startup_page`, e il processore precedente l'ha già lasciata. Lo stack
    // appartiene a questo, che è fermo.
    let written = unsafe {
        nova_hal::write_startup_page(page, writable, sleeper.stack_top(), argument, resume)
    };
    assert!(
        written.is_ok(),
        "codice di ripresa non scritto: {written:?}"
    );
    let is_awake = || sleeper.state.load(Ordering::Acquire) == AWAKE;
    // SAFETY: il processore è fermo per sempre in `leave_processor`, o appena riacceso, e la pagina è pronta.
    let started =
        unsafe { processors::restart(nova_hal::controller_of(sleeper.index), page, is_awake) };
    assert!(started, "il processore {} non riparte", sleeper.index);
}

/// Primo codice di un processore riavviato.
extern "C" fn resume(argument: usize) -> ! {
    // SAFETY: l'argomento viene da `restart`.
    let sleeper = unsafe { Sleeper::from_argument(argument) };
    // SAFETY: il processore è appena partito dal codice di avvio e il numero è il suo.
    unsafe { nova_hal::resume_processor(sleeper.index) };
    time::forget_timer(sleeper.index);
    sleeper.state.store(AWAKE, Ordering::Release);
    sleeper.return_to_thread()
}

/// Sospende il computer dal primo processore. Vero dopo il risveglio.
fn sleep(sleeper: &'static Sleeper, page: u64, writable: *mut u8) -> bool {
    let argument = ptr::from_ref(sleeper).addr();
    // SAFETY: come in `restart`: lo stack serve al risveglio, quando ciò che contiene non conta più.
    let written = unsafe {
        nova_hal::write_startup_page(page, writable, sleeper.stack_top(), argument, wake)
    };
    if written.is_err() {
        return false;
    }
    // tools/nova-dev cerca questa riga.
    println!("Sospensione del computer");
    let date = time::board_date();
    let enabled = nova_hal::disable_interrupts();
    set_wake_address(true);
    sleeper.leave_thread(fall_asleep);
    let woken = sleeper.state.load(Ordering::Acquire) == WOKEN;
    if woken {
        console::init();
        time::resume(date);
    }
    set_wake_address(false);
    nova_hal::restore_interrupts(enabled);
    woken
}

fn set_wake_address(is_set: bool) {
    if let Some(means) = &*MEANS.lock() {
        means.set_wake_address(is_set);
    }
}

/// Sul primo processore, fuori dal suo thread. Ciò che questo ha salvato è già in memoria.
extern "C" fn fall_asleep(argument: usize) -> ! {
    // SAFETY: l'argomento viene da `leave_thread`.
    let sleeper = unsafe { Sleeper::from_argument(argument) };
    // SAFETY: i registri vengono dal firmware, che sa da dove riprendere. Gli altri processori sono fermi e nessuno usa
    // un dispositivo.
    unsafe { nova_hal::sleep(sleeper.registers) };
    sleeper.return_to_thread()
}

/// Primo codice dopo il risveglio.
extern "C" fn wake(argument: usize) -> ! {
    // SAFETY: l'argomento viene da `sleep`.
    let sleeper = unsafe { Sleeper::from_argument(argument) };
    // SAFETY: il firmware è appena passato dal codice di avvio, sul primo processore.
    unsafe { nova_hal::resume_processor(sleeper.index) };
    time::forget_timer(sleeper.index);
    sleeper.state.store(WOKEN, Ordering::Release);
    sleeper.return_to_thread()
}

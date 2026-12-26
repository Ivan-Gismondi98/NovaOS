//! Orologio e timer del kernel.
//!
//! L'orologio usa il contatore ACPI, a frequenza fissa. Il timer del processore serve solo a
//! ricevere un interrupt alla prossima scadenza: se scatta in anticipo, viene riprogrammato.

use core::time::Duration;

use nova_acpi::PowerTimer;
use nova_hal::{Interrupt, Lock, PAGE_SIZE, ReferenceCounter};
use nova_time::{Clock, Full, TimerId, TimerQueue};

use crate::acpi::AcpiTables;
use crate::deferred::{self, Work};
use crate::memory;

pub(crate) const MAX_TIMERS: usize = 64;
/// Attesa prima di riprovare se la coda dei lavori è piena.
const RETRY: u64 = 1_000_000;

struct Time {
    counter: ReferenceCounter,
    clock: Clock,
    timer_frequency: u64,
    timers: TimerQueue<Work, MAX_TIMERS>,
    interrupts: u64,
}

static TIME: Lock<Option<Time>> = Lock::new(None);

/// Avvia orologio e timer e abilita gli interrupt.
///
/// # Panics
///
/// Se la macchina non ha i dispositivi necessari: senza timer il kernel non può proseguire.
pub(crate) fn init(tables: &AcpiTables<'_>) {
    let Some(PowerTimer { port, bits }) = tables.power_timer else {
        panic!("contatore ACPI assente");
    };
    // SAFETY: il firmware dichiara che la porta appartiene al contatore, che è in sola lettura.
    let counter = unsafe { ReferenceCounter::new(port, bits, PowerTimer::FREQUENCY) };

    let controller = match nova_hal::interrupt_controller() {
        Ok(address) => address,
        Err(error) => panic!("controller degli interrupt: {error:?}"),
    };
    let controller = match memory::map_device(controller, PAGE_SIZE) {
        Ok(address) => address,
        Err(error) => panic!("controller degli interrupt non mappato: {error:?}"),
    };
    // SAFETY: la pagina è quella indicata dal processore, appena mappata per sempre e senza cache.
    // `kernel_main` chiama questa funzione una sola volta, dopo l'avvio della HAL.
    unsafe { nova_hal::init_interrupts(controller, on_interrupt) };
    let timer_frequency = match nova_hal::measure_timer(&counter) {
        Ok(frequency) => frequency,
        Err(error) => panic!("timer del processore: {error:?}"),
    };

    let clock = Clock::new(bits, PowerTimer::FREQUENCY, u64::from(counter.read()));
    let mut time = Time {
        counter,
        clock,
        timer_frequency,
        timers: TimerQueue::new(),
        interrupts: 0,
    };
    time.arm();
    *TIME.lock() = Some(time);
    nova_hal::enable_interrupts();

    println!(
        "Interrupt attivi: contatore ACPI a {bits} bit, timer a {} kHz",
        timer_frequency / 1000
    );
    if let Some(processors) = &tables.processors {
        println!("Processori: {}, in uso 1", processors.iter().count());
    }
}

impl Time {
    fn now(&mut self) -> u64 {
        self.clock.update(u64::from(self.counter.read()))
    }

    /// Programma il prossimo interrupt.
    fn arm(&mut self) {
        let now = self.now();
        // Anche senza scadenze il contatore va letto prima che ricominci.
        let limit = self.clock.period() / 4;
        let delay = self
            .timers
            .next_deadline()
            .map_or(limit, |deadline| deadline.saturating_sub(now).min(limit));
        self.arm_after(delay);
    }

    fn arm_after(&self, nanos: u64) {
        let ticks = nova_time::ticks(nanos, self.timer_frequency);
        nova_hal::set_timer(u32::try_from(ticks).unwrap_or(u32::MAX));
    }

    fn on_timer(&mut self) {
        self.interrupts += 1;
        let now = self.now();
        while deferred::has_room() {
            match self.timers.pop_expired(now) {
                // Nessun altro può riempire la coda: gli interrupt sono disabilitati.
                Some(work) => {
                    let _ = deferred::push(work);
                }
                None => return self.arm(),
            }
        }
        self.arm_after(RETRY);
    }
}

fn on_interrupt(interrupt: Interrupt) {
    match interrupt {
        Interrupt::Timer => with(Time::on_timer),
        Interrupt::ControllerError(status) => {
            // Se la coda è piena il messaggio si perde, ma l'errore non blocca il kernel.
            let _ = deferred::push(Work {
                run: |status| println!("Errore del controller degli interrupt: {status:#x}"),
                argument: status as usize,
            });
        }
    }
}

fn with<T>(operation: impl FnOnce(&mut Time) -> T) -> T {
    match TIME.lock().as_mut() {
        Some(time) => operation(time),
        None => panic!("orologio non ancora avviato"),
    }
}

/// Tempo trascorso dall'avvio dell'orologio. Non torna mai indietro.
pub(crate) fn now() -> Duration {
    Duration::from_nanos(with(Time::now))
}

/// Esegue un lavoro dopo l'attesa indicata, mai prima.
pub(crate) fn after(delay: Duration, work: Work) -> Result<TimerId, Full> {
    let delay = u64::try_from(delay.as_nanos()).unwrap_or(u64::MAX);
    with(|time| {
        let deadline = time.now().saturating_add(delay);
        let id = time.timers.insert(deadline, work)?;
        time.arm();
        Ok(id)
    })
}

/// Annulla un timer. Restituisce falso se il lavoro è già passato in esecuzione.
pub(crate) fn cancel(id: TimerId) -> bool {
    with(|time| time.timers.cancel(id).is_some())
}

/// Attende eseguendo nel frattempo i lavori rinviati.
///
/// # Errors
///
/// Se tutti i timer sono occupati.
pub(crate) fn sleep(delay: Duration) -> Result<(), Full> {
    let end = now() + delay;
    // Il lavoro non fa nulla: serve solo l'interrupt che risveglia il processore.
    after(
        delay,
        Work {
            run: |_| {},
            argument: 0,
        },
    )?;
    while now() < end {
        deferred::run_or_wait();
    }
    Ok(())
}

/// Interrupt del timer ricevuti finora.
pub(crate) fn interrupts() -> u64 {
    with(|time| time.interrupts)
}

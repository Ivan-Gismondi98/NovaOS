//! Orologio e timer del kernel.
//!
//! L'orologio usa un contatore a frequenza fissa: quello ACPI su x86-64, quello del processore su ARM64. Leggere il primo è
//! lento, e molto di più in una macchina virtuale: se il processore ne ha uno costante, dopo averlo misurato per un secondo si
//! passa a quello, che si legge senza blocchi. Il primo processore continua a confrontarlo con quello ACPI. Il timer del
//! processore serve solo a ricevere un interrupt alla prossima scadenza: se scatta in anticipo, viene riprogrammato.
//!
//! Delle scadenze si occupa il primo processore; ogni altro segue solo la fine del turno del
//! proprio thread.

use core::sync::atomic::{AtomicI64, AtomicU64, Ordering, fence};
use core::time::Duration;

use nova_abi::CallError;
use nova_acpi::PowerTimer;
use nova_hal::{
    ControllerArea, FirmwareClock, Interrupt, Lock, MAX_PROCESSORS, REFERENCE_NAME,
    ReferenceCounter,
};
use nova_scheduler::ThreadId;
use nova_time::{Clock, Follower, Full, Instant, NANOS_PER_SECOND, Pace, TimerId, TimerQueue};

use crate::acpi::AcpiTables;
use crate::deferred::{self, Work};
use crate::{device, memory, threads};

/// Uno per ogni thread, più quelli dei lavori rinviati.
pub(crate) const MAX_TIMERS: usize = threads::MAX_THREADS + 64;
/// Attesa prima di riprovare se la coda dei lavori è piena.
const RETRY: u64 = 1_000_000;

struct Time {
    /// Assente fino a [`init`].
    source: Option<Source>,
    // Sta nell'area statica fin dall'inizio: è troppo grande per passare dallo stack.
    timers: TimerQueue<Action, MAX_TIMERS>,
}

struct Source {
    counter: ReferenceCounter,
    clock: Clock,
    steady: Steady,
    /// Quante volte il contatore del processore non ha tenuto il passo.
    failures: u8,
}

/// Uso del contatore del processore.
enum Steady {
    /// Manca, non è affidabile o non lo è più.
    Unused,
    /// Si misura da questo istante, se c'è.
    Measuring(Option<Instant>),
    /// È l'orologio.
    Used(Follower),
}

/// Copia di [`Steady::Used`] da leggere senza blocco. La versione cambia prima e dopo i valori; è zero se non si usa.
static VERSION: AtomicU64 = AtomicU64::new(0);
static START_NANOS: AtomicU64 = AtomicU64::new(0);
static START_CYCLES: AtomicU64 = AtomicU64::new(0);
static RATE: AtomicU64 = AtomicU64::new(0);
/// L'ora più avanti che un processore abbia letto: nessuno ne riceve una precedente.
static LATEST: AtomicU64 = AtomicU64::new(0);
/// Tra un confronto con il contatore di riferimento e il successivo, e durata della misura.
const CHECK: u64 = NANOS_PER_SECOND;
/// Dopo questi confronti sbagliati si rinuncia. Uno può dipendere da una macchina virtuale rimasta ferma.
const MAX_FAILURES: u8 = 3;
/// Dopo questo tempo senza differenze, quelle precedenti non contano più.
const RELIABLE: u64 = 60 * NANOS_PER_SECOND;

/// Che cosa fare alla scadenza.
#[derive(Clone, Copy)]
enum Action {
    Run(Work),
    Wake(ThreadId),
}

const NEVER: u64 = u64::MAX;

/// Prossima scadenza, copiata qui per leggerla senza prendere il blocco dell'orologio.
static NEXT_DEADLINE: AtomicU64 = AtomicU64::new(NEVER);
/// Fine del turno su ogni processore.
static TURN_END: [AtomicU64; MAX_PROCESSORS] = [const { AtomicU64::new(NEVER) }; MAX_PROCESSORS];
/// Scadenza per cui il timer di ogni processore è già programmato, o [`NEVER`].
static ARMED: [AtomicU64; MAX_PROCESSORS] = [const { AtomicU64::new(NEVER) }; MAX_PROCESSORS];
/// Frequenza del timer, uguale per tutti i processori.
static TIMER_FREQUENCY: AtomicU64 = AtomicU64::new(0);
/// Attesa massima del primo processore: l'orologio va letto prima che il contatore ricominci.
static LONGEST_WAIT: AtomicU64 = AtomicU64::new(0);
/// Nanosecondi dal 1970 al momento in cui l'orologio segnava zero, oppure zero se la data è ignota.
static START_DATE: AtomicU64 = AtomicU64::new(0);
/// Nanosecondi da aggiungere alla data, vedere [`correct_date`].
static CORRECTION: AtomicI64 = AtomicI64::new(0);
static INTERRUPTS: AtomicU64 = AtomicU64::new(0);

static TIME: Lock<Time> = Lock::new(Time {
    source: None,
    timers: TimerQueue::new(),
});

/// Avvia orologio e timer e abilita gli interrupt.
///
/// # Panics
///
/// Se la macchina non ha i dispositivi necessari: senza timer il kernel non può proseguire.
pub(crate) fn init(tables: &AcpiTables<'_>, date: Option<Duration>) {
    let clock = tables
        .power_timer
        .map(|PowerTimer { port, bits }| FirmwareClock {
            port,
            bits,
            frequency: PowerTimer::FREQUENCY,
        });
    // SAFETY: il firmware dichiara che la porta appartiene al contatore, che è in sola lettura.
    let Some(counter) = (unsafe { ReferenceCounter::new(clock) }) else {
        panic!("{REFERENCE_NAME} assente");
    };
    let (bits, frequency) = (counter.bits(), counter.frequency());

    let areas = tables.processors.and_then(|list| list.interrupt_areas());
    let areas = areas.map(|areas| {
        [areas.shared, areas.processors].map(|area| ControllerArea {
            start: area.start,
            length: area.end - area.start,
        })
    });
    let areas = match nova_hal::interrupt_controller(areas) {
        Ok(areas) => areas,
        Err(error) => panic!("controller degli interrupt: {error:?}"),
    };
    let controller = areas.map(|area| {
        if area.length == 0 {
            return 0;
        }
        match memory::map_device(area.start, area.length) {
            Ok(address) => address,
            Err(error) => panic!("controller degli interrupt non mappato: {error:?}"),
        }
    });
    // SAFETY: i registri sono quelli indicati dalla HAL, appena mappati per sempre e senza cache.
    // `kernel_main` chiama questa funzione una sola volta, dopo l'avvio della HAL.
    unsafe { nova_hal::init_interrupts(controller, on_interrupt) };
    let timer_frequency = match nova_hal::measure_timer(&counter) {
        Ok(frequency) => frequency,
        Err(error) => panic!("timer del processore: {error:?}"),
    };

    let clock = Clock::new(bits, frequency, u64::from(counter.read()));
    TIMER_FREQUENCY.store(timer_frequency, Ordering::Relaxed);
    let longest = if nova_hal::has_steady_cycles() {
        CHECK.min(clock.period() / 4)
    } else {
        clock.period() / 4
    };
    LONGEST_WAIT.store(longest, Ordering::Relaxed);
    TIME.lock().source = Some(Source {
        counter,
        clock,
        steady: if nova_hal::has_steady_cycles() {
            Steady::Measuring(None)
        } else {
            Steady::Unused
        },
        failures: 0,
    });
    if let Some(date) = date {
        // Tra la lettura del loader e questo punto passa meno della precisione, che è di un secondo.
        let start = u64::try_from(date.as_nanos()).unwrap_or(0);
        START_DATE.store(start.saturating_sub(now_nanos()), Ordering::Relaxed);
    }
    arm(0, now_nanos());
    nova_hal::enable_interrupts();

    println!(
        "Interrupt attivi: {REFERENCE_NAME} a {bits} bit, timer a {} kHz",
        timer_frequency / 1000
    );
}

/// Nanosecondi dal 1970, secondo la data che il loader ha letto all'avvio e la sua correzione.
pub(crate) fn date() -> Option<u64> {
    let correction = CORRECTION.load(Ordering::Relaxed);
    Some(first_date()?.saturating_add_signed(correction))
}

/// Come [`date`], senza la correzione.
fn first_date() -> Option<u64> {
    match START_DATE.load(Ordering::Relaxed) {
        0 => None,
        start => Some(start.saturating_add(now_nanos())),
    }
}

/// Sostituisce la correzione della data. La data corretta non può precedere il 1970.
pub(crate) fn correct_date(seconds: i64) -> Result<(), CallError> {
    let date = first_date().ok_or(CallError::Unavailable)?;
    let correction = seconds.checked_mul(1_000_000_000);
    let correction = correction.filter(|correction| date.checked_add_signed(*correction).is_some());
    CORRECTION.store(correction.ok_or(CallError::Argument)?, Ordering::Relaxed);
    Ok(())
}

/// Secondi dell'orologio della scheda madre, che continua a contare durante la sospensione.
pub(crate) fn board_date() -> Option<u64> {
    let date = nova_hal::board_date()?;
    nova_time::calendar_seconds(
        [date.year, date.month.into(), date.day.into()],
        [date.hour, date.minute, date.second],
    )
}

/// Il timer del processore indicato ha perso la propria scadenza.
pub(crate) fn forget_timer(processor: usize) {
    ARMED[processor].store(NEVER, Ordering::Relaxed);
}

/// Riprende dopo una sospensione cominciata alla data `before`, da [`board_date`]. L'orologio non conta il tempo passato, la
/// data sì. Va chiamata dal primo processore con gli interrupt disabilitati.
pub(crate) fn resume(before: Option<u64>) {
    if let Some(source) = &mut TIME.lock().source {
        // Il firmware può aver azzerato il contatore del processore, anche solo su alcuni.
        source.stop_steady(false);
        source.clock.resume(u64::from(source.counter.read()));
    }
    let asleep = before
        .zip(board_date())
        .map_or(0, |(before, after)| after.saturating_sub(before));
    let start = START_DATE.load(Ordering::Relaxed);
    if start != 0 {
        START_DATE.store(
            start.saturating_add(asleep.saturating_mul(1_000_000_000)),
            Ordering::Relaxed,
        );
    }
    arm(0, now_nanos());
    println!("Sospensione durata {asleep} secondi");
}

impl Source {
    fn now(&mut self) -> u64 {
        let nanos = match &self.steady {
            Steady::Used(follower) => follower.pace().nanos(nova_hal::ordered_cycles()),
            _ => self.clock.update(u64::from(self.counter.read())),
        };
        never_back(nanos)
    }

    /// Legge entrambi i contatori. `None` se tra le letture è passato troppo tempo, per esempio perché la macchina virtuale
    /// si è fermata: il momento esatto non si sa.
    fn instant(&mut self) -> Option<Instant> {
        /// Cicli: su ogni processore almeno 5 microsecondi e meno di 500.
        const LONGEST: u64 = 100_000;
        (0..5).find_map(|_| {
            let before = nova_hal::ordered_cycles();
            let nanos = self.clock.update(u64::from(self.counter.read()));
            let after = nova_hal::ordered_cycles();
            let elapsed = after.checked_sub(before)?;
            (elapsed <= LONGEST).then_some(Instant {
                nanos,
                cycles: before + elapsed / 2,
            })
        })
    }

    /// Fa avanzare misura e confronti. Va chiamata dal primo processore, più spesso di quanto il contatore di riferimento
    /// ricominci.
    fn check_steady(&mut self) {
        // Il secondo valore è lo stesso istante secondo l'orologio in uso, che può scostarsi da quello di riferimento.
        let last = match &self.steady {
            Steady::Unused => return,
            Steady::Measuring(first) => first.map(|first| (first, first.nanos)),
            Steady::Used(follower) => {
                let last = follower.last();
                Some((last, follower.pace().nanos(last.cycles)))
            }
        };
        let now = self.now();
        if last.is_some_and(|(_, nanos)| now.saturating_sub(nanos) < CHECK) {
            return;
        }
        let Some(instant) = self.instant() else {
            return;
        };
        let Some((last, _)) = last else {
            self.steady = Steady::Measuring(Some(instant));
            return;
        };
        match &mut self.steady {
            Steady::Used(follower) => {
                let before = *follower.pace();
                if follower.check(instant) {
                    if follower.age() > RELIABLE {
                        self.failures = 0;
                    }
                    if *follower.pace() != before {
                        publish(Some(follower.pace()));
                    }
                    return;
                }
                self.failures += 1;
                self.stop_steady(self.failures < MAX_FAILURES);
                report(
                    |_| {
                        println!(
                            "Orologio: il contatore del processore non ha tenuto il passo, si usa quello ACPI"
                        );
                    },
                    0,
                );
            }
            _ => match Follower::new(last, instant) {
                Some(mut follower) => {
                    follower.advance_to(LATEST.load(Ordering::Relaxed));
                    let pace = *follower.pace();
                    publish(Some(&pace));
                    self.steady = Steady::Used(follower);
                    report(
                        |mega| println!("Orologio: contatore del processore a {mega} MHz"),
                        usize::try_from(pace.frequency() / 1_000_000).unwrap_or(0),
                    );
                }
                None => self.steady = Steady::Unused,
            },
        }
    }

    /// Torna al contatore di riferimento.
    fn stop_steady(&mut self, can_retry: bool) {
        publish(None);
        // Il tempo passato dall'ultimo confronto è già contato.
        self.clock.update(u64::from(self.counter.read()));
        self.clock.set(LATEST.load(Ordering::Relaxed));
        self.steady = if can_retry {
            Steady::Measuring(None)
        } else {
            Steady::Unused
        };
    }
}

/// Scrive un messaggio appena possibile. Se la coda è piena si perde, senza conseguenze.
fn report(run: fn(usize), argument: usize) {
    let _ = deferred::push(Work { run, argument });
}

/// Va chiamata con il blocco dell'orologio: chi scrive è uno solo.
fn publish(pace: Option<&Pace>) {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    VERSION.store(0, Ordering::Relaxed);
    fence(Ordering::Release);
    if let Some(pace) = pace {
        START_NANOS.store(pace.start.nanos, Ordering::Relaxed);
        START_CYCLES.store(pace.start.cycles, Ordering::Relaxed);
        RATE.store(pace.rate, Ordering::Relaxed);
        VERSION.store(COUNT.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Release);
    }
}

pub(crate) fn uses_processor_counter() -> bool {
    VERSION.load(Ordering::Relaxed) != 0
}

/// L'ora senza blocco, se il contatore del processore è l'orologio.
fn steady_nanos() -> Option<u64> {
    let version = VERSION.load(Ordering::Acquire);
    if version == 0 {
        return None;
    }
    let pace = Pace {
        start: Instant {
            nanos: START_NANOS.load(Ordering::Relaxed),
            cycles: START_CYCLES.load(Ordering::Relaxed),
        },
        rate: RATE.load(Ordering::Relaxed),
    };
    let nanos = pace.nanos(nova_hal::ordered_cycles());
    fence(Ordering::Acquire);
    (VERSION.load(Ordering::Relaxed) == version).then(|| never_back(nanos))
}

/// I contatori di due processori possono differire di poco.
fn never_back(nanos: u64) -> u64 {
    LATEST.fetch_max(nanos, Ordering::Relaxed).max(nanos)
}

/// Rinuncia al contatore del processore.
pub(crate) fn use_reference(reason: &str) {
    let mut time = TIME.lock();
    if let Some(source) = &mut time.source
        && !matches!(source.steady, Steady::Unused)
    {
        source.stop_steady(false);
        drop(time);
        println!("Orologio: {reason}, si usa quello ACPI");
    }
}

impl Time {
    fn now(&mut self) -> u64 {
        match &mut self.source {
            Some(source) => source.now(),
            None => panic!("orologio non ancora avviato"),
        }
    }

    fn insert(&mut self, delay: Duration, action: Action) -> Result<TimerId, Full> {
        let delay = u64::try_from(delay.as_nanos()).unwrap_or(NEVER);
        let deadline = self.now().saturating_add(delay);
        let id = self.timers.insert(deadline, action)?;
        if deadline < NEXT_DEADLINE.load(Ordering::Relaxed) {
            NEXT_DEADLINE.store(deadline, Ordering::Relaxed);
            // Il primo processore deve anticipare il proprio timer.
            nova_hal::wake_processor(0);
        }
        Ok(id)
    }

    /// Esegue le azioni scadute.
    fn expire(&mut self) {
        if let Some(source) = &mut self.source {
            source.check_steady();
        }
        let now = self.now();
        let next = loop {
            if !deferred::has_room() {
                break now + RETRY;
            }
            match self.timers.pop_expired(now) {
                // Se un altro processore ha appena occupato l'ultimo posto, il lavoro si rinvia.
                Some(Action::Run(work)) => {
                    if deferred::push(work).is_err() {
                        let _ = self.timers.insert(now, Action::Run(work));
                    }
                }
                Some(Action::Wake(thread)) => threads::unpark(thread),
                None => break self.timers.next_deadline().unwrap_or(NEVER),
            }
        };
        NEXT_DEADLINE.store(next, Ordering::Relaxed);
    }
}

/// Programma il prossimo interrupt del timer sul processore corrente.
///
/// Se ne arriverà già uno prima, basta quello: lo riprogrammerà. Scrivere al controller a ogni cambio di thread
/// costerebbe più del cambio stesso, soprattutto in una macchina virtuale.
fn arm(processor: usize, now: u64) {
    let mut deadline = TURN_END[processor].load(Ordering::Relaxed);
    if processor == 0 {
        deadline = deadline
            .min(NEXT_DEADLINE.load(Ordering::Relaxed))
            .min(now + LONGEST_WAIT.load(Ordering::Relaxed));
    }
    if deadline >= ARMED[processor].load(Ordering::Relaxed) {
        return;
    }
    ARMED[processor].store(deadline, Ordering::Relaxed);
    let ticks = nova_time::ticks(
        deadline.saturating_sub(now),
        TIMER_FREQUENCY.load(Ordering::Relaxed),
    );
    nova_hal::set_timer(u32::try_from(ticks).unwrap_or(u32::MAX));
}

/// Stabilisce la fine del turno sul processore corrente. Va chiamata con gli interrupt
/// disabilitati.
pub(crate) fn set_turn_end(processor: usize, end: Option<u64>, now: u64) {
    TURN_END[processor].store(end.unwrap_or(NEVER), Ordering::Relaxed);
    arm(processor, now);
}

fn on_interrupt(interrupt: Interrupt) {
    let processor = nova_hal::processor_index();
    match interrupt {
        Interrupt::Timer => {
            INTERRUPTS.fetch_add(1, Ordering::Relaxed);
            ARMED[processor].store(NEVER, Ordering::Relaxed);
            if processor == 0 {
                TIME.lock().expire();
            }
            let now = now_nanos();
            if now >= TURN_END[processor].load(Ordering::Relaxed) {
                threads::on_turn_end();
            } else {
                arm(processor, now);
            }
        }
        Interrupt::Wake => {
            // Prima il timer: il cambio di thread può ritornare molto dopo. Il motivo del risveglio può
            // essere una scadenza vicina, che riguarda solo il primo processore.
            let next = NEXT_DEADLINE.load(Ordering::Relaxed);
            if processor == 0 && next < ARMED[processor].load(Ordering::Relaxed) {
                arm(processor, now_nanos());
            }
            threads::on_wake();
        }
        Interrupt::Device(index) => device::on_interrupt(index),
        Interrupt::ControllerError(status) => {
            // Se la coda è piena il messaggio si perde, ma l'errore non blocca il kernel.
            let _ = deferred::push(Work {
                run: |status| println!("Errore del controller degli interrupt: {status:#x}"),
                argument: status as usize,
            });
        }
    }
}

pub(crate) fn now_nanos() -> u64 {
    steady_nanos().unwrap_or_else(|| TIME.lock().now())
}

/// Tempo trascorso dall'avvio dell'orologio. Non torna mai indietro.
pub(crate) fn now() -> Duration {
    Duration::from_nanos(now_nanos())
}

/// Esegue un lavoro dopo l'attesa indicata, mai prima.
pub(crate) fn after(delay: Duration, work: Work) -> Result<TimerId, Full> {
    TIME.lock().insert(delay, Action::Run(work))
}

/// Risveglia un thread dopo l'attesa indicata.
pub(crate) fn wake_after(delay: Duration, thread: ThreadId) -> Result<TimerId, Full> {
    TIME.lock().insert(delay, Action::Wake(thread))
}

/// Annulla un timer. Restituisce falso se è già scaduto.
pub(crate) fn cancel(id: TimerId) -> bool {
    TIME.lock().timers.cancel(id).is_some()
}

/// Ferma il thread corrente almeno per il tempo indicato.
///
/// # Errors
///
/// Se tutti i timer sono occupati.
pub(crate) fn sleep(delay: Duration) -> Result<(), Full> {
    let end = now() + delay;
    let timer = wake_after(delay, threads::current())?;
    while now() < end {
        threads::park();
    }
    // Di norma è già scaduto; altrimenti occuperebbe un posto senza motivo.
    cancel(timer);
    Ok(())
}

/// Interrupt del timer ricevuti finora da tutti i processori.
pub(crate) fn interrupts() -> u64 {
    INTERRUPTS.load(Ordering::Relaxed)
}

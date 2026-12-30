//! Thread del kernel.
//!
//! Le regole di scelta stanno in `nova-scheduler`; qui si applicano: stack, cambio di contesto,
//! risvegli e scadenza dei turni. Un thread può essere interrotto in ogni punto in cui gli
//! interrupt sono abilitati, quindi mai mentre usa un [`Lock`].

use alloc::boxed::Box;
use alloc::sync::Arc;
use core::mem;
use core::ptr;

use nova_abi::Profile;
use nova_hal::{Access, Context, Guard, Lock, MAX_PROCESSORS, Position, Redirection, VectorState};
use nova_scheduler::{Affinity, Class, Leave, Limits, Place, Policy, Scheduler, ThreadId};

use crate::memory::{self, MemoryError, Pages};
use crate::object::Event;
use crate::process::Process;
use crate::sync::Semaphore;
use crate::time;

pub(crate) const MAX_THREADS: usize = 1024;
pub(crate) const STACK_SIZE: u64 = 64 * 1024;

/// Che cosa interrompe il programma di un thread, vedere `Call::InterruptProgram`.
pub(crate) struct Interruption {
    pub(crate) events: [Option<Arc<Event>>; 2],
    /// `u64::MAX` se manca.
    pub(crate) deadline: u64,
    pub(crate) redirection: Redirection,
}

struct Threads {
    scheduler: Scheduler<MAX_THREADS, MAX_PROCESSORS>,
    contexts: [Context; MAX_THREADS],
    stacks: [Option<Pages>; MAX_THREADS],
    /// Contesto di ogni processore quando non ha thread da eseguire.
    idle: [Context; MAX_PROCESSORS],
    /// Istante da cui il processore esegue il thread attuale.
    since: [u64; MAX_PROCESSORS],
    /// Spazio di indirizzamento del programma in esecuzione in ogni thread, zero per il kernel.
    spaces: [u64; MAX_THREADS],
    /// Punto del kernel a cui torna ogni programma.
    returns: [Context; MAX_THREADS],
    programs: [*const Arc<Process>; MAX_THREADS],
    /// Indirizzo dei dati del programma propri di ogni thread.
    pointers: [u64; MAX_THREADS],
    /// Destinazione delle chiamate di ogni thread a un altro sistema.
    redirections: [Option<Redirection>; MAX_THREADS],
    interruptions: [Option<Interruption>; MAX_THREADS],
    /// Dove si trovava il programma di ogni thread nell'ultima interruzione o chiamata a un altro sistema.
    positions: [Position; MAX_THREADS],
    /// Numero del processo in esecuzione in ogni thread.
    owners: [u64; MAX_THREADS],
    /// Registri vettoriali del programma di ogni thread, quando non è in esecuzione.
    vectors: [VectorState; MAX_THREADS],
    /// Spazio attivo su ogni processore, zero per quello del kernel.
    active: [u64; MAX_PROCESSORS],
    /// Ultimo processo eseguito da ogni processore, anche se è già terminato.
    last_owners: [u64; MAX_PROCESSORS],
    /// Thread che recupera le risorse di quelli terminati.
    cleaner: Option<ThreadId>,
}

// SAFETY: i puntatori in `programs` si usano solo dal thread corrispondente, vedere
// `with_current_program`.
unsafe impl Send for Threads {}

static THREADS: Lock<Threads> = Lock::new(Threads {
    scheduler: Scheduler::new(),
    contexts: [Context::EMPTY; MAX_THREADS],
    stacks: [const { None }; MAX_THREADS],
    idle: [Context::EMPTY; MAX_PROCESSORS],
    since: [0; MAX_PROCESSORS],
    spaces: [0; MAX_THREADS],
    returns: [Context::EMPTY; MAX_THREADS],
    programs: [ptr::null(); MAX_THREADS],
    pointers: [0; MAX_THREADS],
    redirections: [None; MAX_THREADS],
    interruptions: [const { None }; MAX_THREADS],
    positions: [Position::START; MAX_THREADS],
    owners: [0; MAX_THREADS],
    vectors: [VectorState::INITIAL; MAX_THREADS],
    active: [0; MAX_PROCESSORS],
    last_owners: [0; MAX_PROCESSORS],
    cleaner: None,
});

impl Threads {
    /// Prepara il processore per il thread scelto, prima di riprenderlo: spazio di indirizzamento e
    /// previsioni. Un thread del kernel non usa mai lo
    /// spazio di un processo, che potrebbe terminare.
    fn activate_space(&mut self, processor: usize, thread: Option<ThreadId>) {
        let space = thread.map_or(0, |id| self.spaces[id.slot()]);
        if self.active[processor] != space {
            self.active[processor] = space;
            let root = if space == 0 {
                memory::kernel_root()
            } else {
                space
            };
            // SAFETY: gli interrupt sono disabilitati. Lo spazio di un programma esiste finché il suo
            // thread non esce da `run_program`.
            unsafe { nova_hal::activate_space(root) };
        }
        if let Some(id) = thread
            && space != 0
        {
            // Il numero non si riusa, a differenza dello spazio: due processi non si confondono mai.
            let owner = self.owners[id.slot()];
            if self.last_owners[processor] != owner {
                self.last_owners[processor] = owner;
                nova_hal::forget_predictions();
            }
            // SAFETY: gli interrupt sono disabilitati. Prima che il programma parta il valore non
            // conta, poi è quello salvato da `run_user`.
            unsafe { nova_hal::set_user_stack(&self.returns[id.slot()], self.pointers[id.slot()]) };
        }
    }

    /// Conserva l'indirizzo dei dati del thread, che in alcuni processori il programma cambia senza il kernel.
    fn save_pointer(&mut self, thread: Option<ThreadId>) {
        if let Some(id) = thread
            && self.spaces[id.slot()] != 0
        {
            let known = self.pointers[id.slot()];
            self.pointers[id.slot()] = nova_hal::thread_pointer(known);
        }
    }

    /// Salva i registri vettoriali di un programma e carica quelli del successivo.
    fn exchange_vectors(&mut self, previous: Option<ThreadId>, next: Option<ThreadId>) {
        // Un thread del kernel non li usa: può trovare quelli di un altro, senza leggerli.
        let has_program = |id: &ThreadId| self.spaces[id.slot()] != 0;
        let (previous, next) = (previous.filter(has_program), next.filter(has_program));
        if let Some(id) = previous {
            self.vectors[id.slot()].save();
        }
        if let Some(id) = next {
            self.vectors[id.slot()].restore();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpawnError {
    TooManyThreads,
    /// Nessuno dei processori indicati è attivo.
    NoProcessor,
    Memory(MemoryError),
}

/// Permette di attendere la fine di un thread. Eliminarlo non ferma il thread.
pub(crate) struct Handle {
    id: ThreadId,
    ended: Arc<Semaphore>,
}

impl Handle {
    pub(crate) fn id(&self) -> ThreadId {
        self.id
    }

    pub(crate) fn join(self) {
        self.ended.acquire();
    }
}

/// Avvia un thread, nello stesso gruppo di quello corrente. Il lavoro comincia appena un processore
/// è libero.
pub(crate) fn spawn(
    class: Class,
    affinity: Affinity,
    work: impl FnOnce() + Send + 'static,
) -> Result<Handle, SpawnError> {
    spawn_in_group(class, affinity, Membership::Same, work)
}

/// Rapporto tra un nuovo thread e quello che lo avvia.
#[derive(Clone, Copy)]
pub(crate) enum Membership {
    /// Dello stesso processo, o del kernel.
    Same,
    /// Di un nuovo processo nello stesso gruppo.
    NewProcess,
    /// Di un nuovo processo, che apre un gruppo interno a quello corrente.
    NewGroup(Limits),
}

/// Come [`spawn`], anche per un nuovo processo.
pub(crate) fn spawn_in_group(
    class: Class,
    affinity: Affinity,
    membership: Membership,
    work: impl FnOnce() + Send + 'static,
) -> Result<Handle, SpawnError> {
    if !(0..MAX_PROCESSORS).any(|index| nova_hal::is_online(index) && affinity.0 >> index & 1 != 0)
    {
        return Err(SpawnError::NoProcessor);
    }
    let ended = Arc::new(Semaphore::new(0));
    let signal = Arc::clone(&ended);
    let work: Work = Box::new(move || {
        work();
        signal.release();
    });
    let stack = Pages::new(STACK_SIZE, Access::READ_WRITE).map_err(SpawnError::Memory)?;
    // Un puntatore a una closure occupa due registri: un secondo contenitore lo riduce a uno.
    let work = Box::new(work);

    let mut has_cleaned = false;
    let (mut threads, id) = loop {
        let mut threads = THREADS.lock();
        let current = threads.scheduler.running(nova_hal::processor_index());
        let group = current.and_then(|id| threads.scheduler.group(id));
        let scheduler = &mut threads.scheduler;
        let is_descendant = match membership {
            Membership::Same => current.is_some_and(|id| scheduler.is_descendant(id)),
            // Un processo fuori da ogni gruppo non discende da un'applicazione.
            Membership::NewProcess => group.is_some(),
            Membership::NewGroup(_) => false,
        };
        let result = match membership {
            Membership::NewGroup(limits) => scheduler.add(class, affinity, group, Some(limits)),
            _ if is_descendant => scheduler.add_descendant(class, affinity, group),
            _ => scheduler.add(class, affinity, group, None),
        };
        if let Ok(id) = result {
            break (threads, id);
        }
        if has_cleaned {
            return Err(SpawnError::TooManyThreads);
        }
        // Chi libera i posti dei thread terminati può essere in ritardo, se i processori sono occupati.
        drop(threads);
        clean();
        has_cleaned = true;
    };
    let argument = Box::into_raw(work).addr();
    // SAFETY: lo stack è nuovo, allineato alla pagina e resta assegnato al thread fino alla fine.
    threads.contexts[id.slot()] =
        unsafe { Context::new(stack.start() + STACK_SIZE, enter, argument) };
    threads.stacks[id.slot()] = Some(stack);
    let notify = threads.scheduler.processor_to_notify();
    drop(threads);
    if let Some(processor) = notify {
        nova_hal::wake_processor(processor);
    }
    Ok(Handle { id, ended })
}

type Work = Box<dyn FnOnce() + Send>;

/// Primo codice di ogni thread, dopo il cambio di contesto.
extern "C" fn enter(argument: usize) -> ! {
    // SAFETY: `switch` ha lasciato il blocco in uso per il thread ripreso.
    unsafe { THREADS.release() };
    nova_hal::enable_interrupts();
    // SAFETY: `spawn` ha ceduto il valore a questo thread, che lo riprende una sola volta.
    let work = unsafe { Box::from_raw(argument as *mut Work) };
    work();
    switch(Leave::Ended);
    unreachable!("thread terminato e ripreso")
}

/// Lascia il thread attuale e passa al prossimo scelto dallo scheduler. Ritorna quando il thread
/// viene ripreso, anche su un altro processore.
fn switch(leave: Leave) {
    let enabled = nova_hal::disable_interrupts();
    let processor = nova_hal::processor_index();
    // Prima del blocco: anche l'orologio ne usa uno.
    let now = time::now_nanos();

    let mut guard = THREADS.lock();
    let threads = &mut *guard;
    let elapsed = now.saturating_sub(threads.since[processor]);
    threads.since[processor] = now;
    let previous = threads.scheduler.running(processor);
    let next = threads.scheduler.switch(processor, leave, now, elapsed);
    if leave == Leave::Ended
        && let Some(cleaner) = threads.cleaner
    {
        threads.scheduler.wake(cleaner);
    }
    let next_choice = threads.scheduler.next_choice(processor, now);
    time::set_turn_end(processor, next_choice, now);
    if let Some(other) = threads.scheduler.processor_to_notify() {
        nova_hal::wake_processor(other);
    }

    if previous == next {
        drop(guard);
    } else {
        nova_hal::forget_returns();
        threads.save_pointer(previous);
        threads.activate_space(processor, next);
        threads.exchange_vectors(previous, next);
        let mut context = |id: Option<ThreadId>| match id {
            Some(id) => &raw mut threads.contexts[id.slot()],
            None => &raw mut threads.idle[processor],
        };
        let (from, to) = (context(previous), context(next));
        // Il blocco passa a chi viene ripreso, che lo libera: fino ad allora nessun altro
        // processore può riprendere il contesto precedente, non ancora salvato.
        mem::forget(guard);
        // SAFETY: gli interrupt sono disabilitati. `to` è il contesto di un thread che era pronto,
        // quindi fermo, oppure quello inattivo di questo processore.
        unsafe {
            nova_hal::switch_context(from, to);
            THREADS.release();
        }
    }
    nova_hal::restore_interrupts(enabled);
}

/// Affida allo scheduler il processore corrente, che si trova nella posizione indicata. Va chiamata con gli interrupt disabilitati.
pub(crate) fn run_processor(place: Place) -> ! {
    let processor = nova_hal::processor_index();
    THREADS.lock().scheduler.set_online(processor, place);
    switch(Leave::Preempted);
    loop {
        // Ogni thread pronto arriva insieme a un interrupt, che lo mette in esecuzione.
        nova_hal::wait_for_interrupt();
    }
}

/// Posizione di un processore affidato allo scheduler.
pub(crate) fn place(processor: usize) -> Option<Place> {
    THREADS.lock().scheduler.place(processor)
}

/// Avvia il thread che recupera le risorse di quelli terminati.
pub(crate) fn init() {
    let cleaner = spawn(Class::Interactive, Affinity::ANY, || {
        loop {
            clean();
            park();
        }
    });
    match cleaner {
        Ok(handle) => THREADS.lock().cleaner = Some(handle.id()),
        Err(error) => panic!("thread di servizio non avviato: {error:?}"),
    }
}

fn clean() {
    loop {
        let mut threads = THREADS.lock();
        let Some(id) = threads.scheduler.ended() else {
            return;
        };
        // Il blocco garantisce che il cambio di contesto finale sia concluso: nessuno usa più lo
        // stack.
        let stack = threads.stacks[id.slot()].take();
        threads.scheduler.remove(id);
        drop(threads);
        drop(stack);
    }
}

/// Esegue un programma nel thread corrente e ritorna quando [`leave_program`] lo chiude.
///
/// # Safety
///
/// `entry` e `stack` devono appartenere alla memoria utente di `process`.
pub(crate) unsafe fn run_program(
    process: &Arc<Process>,
    entry: u64,
    stack: u64,
    arguments: [u64; 3],
) {
    let _ = nova_hal::disable_interrupts();
    let processor = nova_hal::processor_index();
    let id = current();

    let mut threads = THREADS.lock();
    threads.spaces[id.slot()] = process.root();
    threads.programs[id.slot()] = process;
    threads.owners[id.slot()] = process.id();
    threads.pointers[id.slot()] = 0;
    threads.redirections[id.slot()] = None;
    threads.positions[id.slot()] = Position::START;
    // Nei registri ci sono ancora i dati dell'ultimo programma eseguito da questo processore.
    threads.vectors[id.slot()] = VectorState::INITIAL;
    threads.vectors[id.slot()].restore();
    threads.activate_space(processor, Some(id));
    let saved = &raw mut threads.returns[id.slot()];
    drop(threads);
    // SAFETY: gli interrupt sono disabilitati e lo spazio è attivo. Il punto di ritorno sta in una
    // tabella statica, nel posto di questo thread, e `switch` lo usa a ogni ripresa.
    unsafe { nova_hal::run_user(saved, entry, stack, arguments) };

    // Il programma può essere finito su un altro processore.
    let mut threads = THREADS.lock();
    threads.spaces[id.slot()] = 0;
    threads.programs[id.slot()] = ptr::null();
    threads.activate_space(nova_hal::processor_index(), Some(id));
    let interruption = threads.interruptions[id.slot()].take();
    drop(threads);
    nova_hal::enable_interrupts();
    drop(interruption);
}

/// Chiude il programma del thread corrente. Le funzioni in corso vengono abbandonate, quindi non
/// devono possedere valori da eliminare.
pub(crate) fn leave_program() -> ! {
    let _ = nova_hal::disable_interrupts();
    let id = current();
    let threads = THREADS.lock();
    assert!(
        threads.spaces[id.slot()] != 0,
        "nessun programma da chiudere"
    );
    let saved = &raw const threads.returns[id.slot()];
    drop(threads);
    // SAFETY: il programma è in corso, quindi il punto di ritorno è valido. Chi chiama rispetta la
    // condizione sui valori.
    unsafe { nova_hal::leave_user(saved) }
}

/// Cambia l'indirizzo dei dati propri del thread corrente, che sta eseguendo un programma.
pub(crate) fn set_pointer(address: u64) {
    let id = current();
    // Con gli interrupt disabilitati il thread non cambia processore tra le due operazioni.
    let mut threads = THREADS.lock();
    threads.pointers[id.slot()] = address;
    nova_hal::set_thread_pointer(address);
}

/// Cambia la destinazione delle chiamate del thread corrente a un altro sistema.
pub(crate) fn set_redirection(redirection: Option<Redirection>) {
    let id = current();
    THREADS.lock().redirections[id.slot()] = redirection;
}

pub(crate) fn redirection() -> Option<Redirection> {
    let id = current();
    THREADS.lock().redirections[id.slot()]
}

/// Destinazione del programma del thread corrente, che ha chiamato il kernel di un altro sistema. Ne conserva la
/// posizione.
pub(crate) fn redirect(position: Position) -> Option<Redirection> {
    let slot = current().slot();
    let mut threads = THREADS.lock();
    let redirection = threads.redirections[slot]?;
    threads.positions[slot] = position;
    Some(redirection)
}

/// Cambia ciò che interrompe il programma del thread corrente.
pub(crate) fn set_interruption(interruption: Option<Interruption>) {
    let id = current();
    let previous = mem::replace(&mut THREADS.lock().interruptions[id.slot()], interruption);
    // Senza il blocco: può liberare memoria.
    drop(previous);
}

/// Se è arrivato ciò che interrompe il programma del thread corrente, ne conserva la posizione.
pub(crate) fn interrupt_program(position: Position) -> Option<Redirection> {
    let slot = current().slot();
    // Prima del blocco: chi ha quello dell'orologio può risvegliare un thread, quindi attendere questo.
    let now = time::now_nanos();
    let mut threads = THREADS.lock();
    let interruption = threads.interruptions[slot].as_mut()?;
    let is_late = interruption.deadline != u64::MAX && now >= interruption.deadline;
    if is_late {
        interruption.deadline = u64::MAX;
    }
    let events = interruption.events.iter().flatten();
    // Tutti, senza fermarsi al primo.
    let arrived = events.fold(is_late, |arrived, event| event.take() | arrived);
    let redirection = interruption.redirection;
    if !arrived {
        return None;
    }
    threads.positions[slot] = position;
    Some(redirection)
}

pub(crate) fn interrupted() -> Position {
    let id = current();
    THREADS.lock().positions[id.slot()]
}

/// Esegue un'operazione sul processo del programma in corso nel thread corrente.
///
/// # Panics
///
/// Se il thread non sta eseguendo un programma.
pub(crate) fn with_current_program<T>(operation: impl FnOnce(&Arc<Process>) -> T) -> T {
    let id = current();
    let process = THREADS.lock().programs[id.slot()];
    assert!(!process.is_null(), "nessun programma in corso");
    // SAFETY: `run_program` tiene un riferimento al processo finché il programma è in corso, e solo
    // questo thread può chiuderlo.
    operation(unsafe { &*process })
}

/// Indica se il programma del thread corrente deve terminare. Falso per i thread del kernel.
pub(crate) fn is_program_stopping() -> bool {
    let id = current();
    let process = THREADS.lock().programs[id.slot()];
    // SAFETY: come in `with_current_program`.
    !process.is_null() && unsafe { &*process }.is_stopping()
}

/// Il thread in esecuzione su questo processore.
///
/// # Panics
///
/// Se il codice non appartiene a un thread.
pub(crate) fn current() -> ThreadId {
    let threads = THREADS.lock();
    match threads.scheduler.running(nova_hal::processor_index()) {
        Some(id) => id,
        None => panic!("nessun thread in esecuzione"),
    }
}

/// Cede il processore agli altri thread pronti.
pub(crate) fn yield_now() {
    check_can_switch();
    switch(Leave::TurnEnded);
}

/// Attende un [`unpark`]. Può ritornare anche senza motivo: chi chiama controlla la propria
/// condizione e, se serve, torna ad attendere.
pub(crate) fn park() {
    check_can_switch();
    switch(Leave::Waiting);
}

fn check_can_switch() {
    assert!(
        nova_hal::interrupts_enabled(),
        "attesa durante l'uso di un blocco o in un interrupt"
    );
}

/// Risveglia un thread. Se non è ancora in attesa, la sua prossima attesa finisce subito. Si può
/// chiamare durante un interrupt.
pub(crate) fn unpark(id: ThreadId) {
    wake(THREADS.lock(), Some(id));
}

/// Come [`unpark`], ma per il thread che occupa ora il posto indicato: può essere diverso da quello
/// atteso, che riceve allora un risveglio di troppo.
pub(crate) fn unpark_slot(slot: usize) {
    let threads = THREADS.lock();
    let id = threads.scheduler.at(slot);
    wake(threads, id);
}

fn wake(mut threads: Guard<'_, Threads>, id: Option<ThreadId>) {
    let Some(id) = id else {
        return;
    };
    threads.scheduler.wake(id);
    let notify = threads.scheduler.processor_to_notify();
    drop(threads);
    if let Some(processor) = notify {
        nova_hal::wake_processor(processor);
    }
}

/// Chiamata dall'interrupt del timer quando il turno è finito.
pub(crate) fn on_turn_end() {
    switch(Leave::TurnEnded);
}

/// Chiamata quando un processore ha chiesto a questo di controllare i thread pronti.
pub(crate) fn on_wake() {
    let processor = nova_hal::processor_index();
    // Se nel frattempo un altro ha preso il thread, quello attuale può continuare.
    let needed = THREADS.lock().scheduler.processor_to_notify() == Some(processor);
    if needed {
        switch(Leave::Preempted);
    }
}

/// Cambia come i programmi si dividono il tempo, da subito e per tutti.
pub(crate) fn set_profile(profile: Profile) {
    let policy = match profile {
        Profile::Balanced => Policy::BALANCED,
        Profile::Performance => Policy::PERFORMANCE,
        Profile::Efficiency => Policy::EFFICIENCY,
        Profile::Gaming => Policy::GAMING,
        Profile::Creative => Policy::CREATIVE,
        Profile::Development => Policy::DEVELOPMENT,
    };
    let mut threads = THREADS.lock();
    threads.scheduler.set_policy(policy);
    // Chi attendeva la fine di una finestra ora può partire.
    let notify = threads.scheduler.processor_to_notify();
    drop(threads);
    if let Some(processor) = notify {
        nova_hal::wake_processor(processor);
    }
    // tools/nova-dev cerca questa riga.
    println!("Profilo di sistema: {profile:?}");
}

/// Indica l'applicazione in uso con un thread del suo processo.
pub(crate) fn set_focus(id: Option<ThreadId>) {
    THREADS.lock().scheduler.set_foreground(id);
}

/// Tempo di processore usato da un thread, in nanosecondi, fino al suo ultimo cambio.
pub(crate) fn used(id: ThreadId) -> Option<u64> {
    THREADS.lock().scheduler.used(id)
}

/// Come [`used`], per tutto il gruppo del thread.
pub(crate) fn used_by_group(id: ThreadId) -> Option<u64> {
    THREADS.lock().scheduler.used_by_group(id)
}

/// Processori in uso, e nanosecondi passati a eseguire thread.
pub(crate) fn processors() -> (usize, u64) {
    THREADS.lock().scheduler.processors()
}

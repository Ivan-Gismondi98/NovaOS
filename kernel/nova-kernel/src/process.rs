//! Processi: programmi isolati, eseguiti senza privilegi.
//!
//! Gli invarianti di sicurezza sono in `docs/kernel/processi.md`. In breve: ogni dato che arriva da
//! un programma si controlla, e un suo errore termina solo lui.

use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use core::{mem, ptr};

use nova_abi::{DEFAULT_STACK_PAGES, Outcome, PLACED_END, PLACED_START, Usage};
use nova_capability::{CapabilityError, HandleTable};
use nova_elf::Program;
use nova_hal::{Access, Exception, Lock, PAGE_SIZE, Position, Redirection};
use nova_scheduler::{Affinity, Class, Limits, ThreadId};

use crate::deferred::{self, Work};
use crate::memory::{MemoryError, UserSpace};
use crate::object::{Account, Capability, Charge, Event, Object, ThreadEnd};
use crate::sync::Mutex;
use crate::threads::{self, Membership, SpawnError};
use crate::wait::{AddressWaiters, Waiters, wait_for};
use nova_memory::{Budget, CROSSED};

mod calls;

/// Area in cui un processo può aggiungere memoria.
const AREA_SIZE: u64 = 16 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProcessError {
    Thread(SpawnError),
    Handle(CapabilityError),
}

pub(crate) struct Process {
    id: u64,
    space: Lock<UserSpace>,
    class: Class,
    is_supervisor: bool,
    /// È partito con dei limiti, e ha quindi un gruppo di thread proprio.
    has_group: bool,
    area_start: u64,
    handles: Lock<HandleTable<Object>>,
    /// Vedere [`nova_abi::Call::Confine`]. Cambia una volta sola, con il blocco degli handle.
    is_confined: AtomicBool,
    account: Arc<Account>,
    /// Thread partiti e non ancora finiti.
    threads: Lock<Vec<ThreadId>>,
    /// Come sopra, più quelli che stanno per partire.
    thread_count: AtomicUsize,
    max_threads: usize,
    addresses: AddressWaiters,
    kill_requested: AtomicBool,
    outcome: Lock<Option<Outcome>>,
    /// Vero quando memoria e handle sono stati restituiti.
    ended: AtomicBool,
    /// Thread che attendono la fine.
    waiters: Waiters,
    /// Da chi discende, dal più lontano: solo processi ancora in uso quando questo è partito.
    ancestors: Vec<Weak<Process>>,
    descendants: Mutex<Descendants>,
    _charge: Charge,
}

/// Processi avviati da un processo, da quelli che ha avviato e così via, anche se nel frattempo lui è finito.
#[derive(Default)]
struct Descendants {
    /// Fermati tutti insieme: chi parte dopo si ferma subito.
    are_stopped: bool,
    active: Vec<Weak<Process>>,
}

/// Oltre questo numero di antenati restano i più lontani, tra cui l'applicazione.
const MAX_ANCESTORS: usize = 32;

/// Risorse e argomenti di un nuovo processo.
pub(crate) struct Launch {
    pub(crate) arguments: [u64; 2],
    /// Primo handle del processo, che lo riceve come terzo argomento. Senza, riceve zero.
    pub(crate) capability: Option<Capability>,
    /// Thread del solo processo. I limiti valgono comunque.
    pub(crate) max_threads: u32,
    pub(crate) class: Class,
    /// Può avviare processi in tempo reale, vedere [`nova_abi::Priority::Supervisor`].
    pub(crate) is_supervisor: bool,
    /// Aprono un gruppo per il processo e i suoi discendenti. Altrimenti resta in quello di chi lo
    /// avvia.
    pub(crate) limits: Option<Limits>,
    /// Posto tra gli oggetti di chi lo avvia.
    pub(crate) charge: Charge,
    /// Chi lo avvia, se non è il kernel.
    pub(crate) parent: Option<Arc<Process>>,
}

/// Richiesta di [`nova_abi::Call::WatchMemory`], al massimo una per processo.
struct MemoryWatch {
    process: u64,
    event: Arc<Event>,
    budget: Arc<Budget>,
}

static MEMORY_WATCHES: Mutex<Vec<MemoryWatch>> = Mutex::new(Vec::new());

/// Avvisa i processi la cui memoria è uscita dai limiti che hanno indicato.
fn tell_crossed(_: usize) {
    for watch in &*MEMORY_WATCHES.lock() {
        if watch.budget.take_crossed() {
            watch.event.signal();
        }
    }
}

const MAX_HANDLES: usize = 256;
/// Handle e oggetti per chi può avere [`nova_abi::MANY_THREADS`] thread: programmi grandi, che si scambiano molta memoria.
const MANY_HANDLES: usize = 1024;

pub(crate) fn init() {
    nova_hal::set_user_handlers(calls::handle, on_return, on_foreign, on_resume);
}

/// Programma già caricato in memoria, pronto a partire.
pub(crate) struct Image {
    space: UserSpace,
    area_start: u64,
    entry: u64,
    stack: u64,
}

/// `stack_pages` vale zero per la dimensione predefinita. `can_place` indica se il programma può scegliere
/// dove mettere la propria memoria.
pub(crate) fn load(
    program: &Program<'_>,
    stack_pages: u32,
    can_place: bool,
    budget: Arc<Budget>,
) -> Result<Image, MemoryError> {
    let base = random_start(0x0200_0000_0000);
    let area = random_start(0x2000_0000_0000);
    let stack_end = random_start(0x7000_0000_0000);

    let budget_limit = budget.limit();
    let mut space = UserSpace::new(area..area + AREA_SIZE, can_place, budget)?;
    for segment in program.segments() {
        let access = Access {
            write: segment.write,
            execute: segment.execute,
            ..Access::READ
        };
        space.map(base + segment.address, segment.size, access)?;
        space.load(base + segment.address, segment.data)?;
    }
    for (target, addend) in program.relocations() {
        let value = base.wrapping_add(addend);
        space.load(base + target, &value.to_le_bytes())?;
    }
    for segment in program.segments().filter(|segment| segment.execute) {
        space.publish(base + segment.address, segment.size);
    }
    // Sotto lo stack non c'è nulla di mappato: esaurirlo provoca un errore.
    let stack_pages = match stack_pages {
        0 => DEFAULT_STACK_PAGES,
        pages => pages,
    };
    // Meglio rifiutarlo ora che interromperlo quando lo usa.
    if budget_limit <= stack_pages as usize {
        return Err(MemoryError::OutOfFrames);
    }
    let stack_size = u64::from(stack_pages) * PAGE_SIZE;
    space.map_stack(stack_end - stack_size, stack_size)?;
    Ok(Image {
        space,
        area_start: area,
        entry: base + program.entry,
        stack: stack_end,
    })
}

pub(crate) fn launch(image: Image, launch: Launch) -> Result<Arc<Process>, ProcessError> {
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);

    let limit = if launch.max_threads > nova_abi::PROCESS_THREADS {
        MANY_HANDLES
    } else {
        MAX_HANDLES
    };
    let mut handles = HandleTable::new(limit);
    let handle = match launch.capability {
        Some(capability) => handles.insert(capability).map_err(ProcessError::Handle)?,
        None => 0,
    };
    let process = Arc::new(Process {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        space: Lock::new(image.space),
        class: launch.class,
        is_supervisor: launch.is_supervisor,
        has_group: launch.limits.is_some(),
        _charge: launch.charge,
        area_start: image.area_start,
        handles: Lock::new(handles),
        is_confined: AtomicBool::new(false),
        account: Account::with_limit(limit),
        threads: Lock::new(Vec::with_capacity(1)),
        thread_count: AtomicUsize::new(1),
        max_threads: launch.max_threads as usize,
        addresses: AddressWaiters::new(),
        kill_requested: AtomicBool::new(false),
        outcome: Lock::new(None),
        ended: AtomicBool::new(false),
        waiters: Waiters::new(),
        ancestors: launch
            .parent
            .map_or_else(Vec::new, |parent| parent.lineage()),
        descendants: Mutex::default(),
    });
    let is_stopped = process.join_ancestors();
    let running = Arc::clone(&process);
    let [first, second] = launch.arguments;
    let membership = launch
        .limits
        .map_or(Membership::NewProcess, Membership::NewGroup);
    threads::spawn_in_group(launch.class, Affinity::ANY, membership, move || {
        running.add_current_thread();
        // SAFETY: il punto di ingresso è in un segmento eseguibile e lo stack è appena stato
        // mappato, entrambi nella memoria utente del processo.
        unsafe {
            threads::run_program(&running, image.entry, image.stack, [first, second, handle])
        };
        running.remove_current_thread();
    })
    .map_err(|error| {
        process.leave_ancestors();
        ProcessError::Thread(error)
    })?;
    if is_stopped {
        process.kill();
    }
    Ok(process)
}

impl Image {
    /// Aggiunge una copia della memoria a indirizzi scelti di un altro processo.
    fn copy_placed(&mut self, source: &Lock<UserSpace>) -> Result<(), MemoryError> {
        self.space.copy_placed(source)
    }
}

/// Indirizzo variabile, multiplo di una pagina, entro 1 TiB dall'inizio indicato.
fn random_start(start: u64) -> u64 {
    const PAGES: u64 = 1 << 28;
    start + nova_hal::random_address_bits() % PAGES * PAGE_SIZE
}

impl Process {
    /// Numero mai riusato, diverso da zero.
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn root(&self) -> u64 {
        self.space.lock().root()
    }

    /// Stabilisce l'esito e ferma tutti i thread.
    fn finish(&self, outcome: Outcome) {
        // Conta il primo esito.
        self.outcome.lock().get_or_insert(outcome);
        self.kill();
    }

    fn add_current_thread(&self) {
        // Se il processo si sta già fermando, il thread lo scopre alla prima attesa o al primo
        // interrupt.
        self.threads.lock().push(threads::current());
    }

    /// Il thread non esegue più il programma. L'ultimo libera le risorse del processo.
    fn remove_current_thread(&self) {
        let current = threads::current();
        self.threads.lock().retain(|thread| *thread != current);
        if self.thread_count.fetch_sub(1, Ordering::AcqRel) == 1 {
            // Se tutti i thread sono finiti da soli il programma è riuscito.
            self.outcome.lock().get_or_insert(Outcome::Exited(0));
            self.release();
        }
    }

    /// Avvia un altro thread del programma corrente.
    fn start_thread(
        self: &Arc<Self>,
        entry: u64,
        arguments: [u64; 2],
        stack_size: u64,
        end: Arc<ThreadEnd>,
    ) -> Result<(), MemoryError> {
        self.thread_count
            .try_update(Ordering::AcqRel, Ordering::Relaxed, |count| {
                (count < self.max_threads).then_some(count + 1)
            })
            .map_err(|_| MemoryError::OutOfFrames)?;
        let result = self.spawn_thread(entry, arguments, stack_size, end);
        if result.is_err() {
            // Non è mai l'ultimo: sta eseguendo chi ha chiamato.
            self.thread_count.fetch_sub(1, Ordering::AcqRel);
        }
        result
    }

    fn spawn_thread(
        self: &Arc<Self>,
        entry: u64,
        arguments: [u64; 2],
        stack_size: u64,
        end: Arc<ThreadEnd>,
    ) -> Result<(), MemoryError> {
        let (reserved, stack) = {
            let mut space = self.space.lock();
            let pages = (threads::STACK_SIZE / PAGE_SIZE) as usize;
            let reserved = space.reserve(pages).ok_or(MemoryError::OutOfFrames)?;
            (reserved, space.add_stack(stack_size)?)
        };
        let running = Arc::clone(self);
        let result = threads::spawn(self.class, Affinity::ANY, move || {
            running.add_current_thread();
            let [first, second] = arguments;
            // SAFETY: chi chiama ha controllato che `entry` sia nella memoria utente, e lo stack è
            // appena stato mappato.
            unsafe { threads::run_program(&running, entry, stack, [first, second, 0]) };
            // Assente solo se il processo ha già restituito tutto.
            let _ = running.space.lock().remove_stack(stack);
            drop(reserved);
            end.set();
            drop(end);
            running.remove_current_thread();
        });
        if result.is_err() {
            self.space.lock().remove_stack(stack)?;
            return Err(MemoryError::OutOfFrames);
        }
        Ok(())
    }

    /// Restituisce memoria e handle, che altri processi possono attendere.
    fn release(&self) {
        let owners = self.space.lock().clear();
        let mut watches = MEMORY_WATCHES.lock();
        watches.retain(|watch| watch.process != self.id);
        if watches.is_empty() {
            // A riposo lo heap contiene ciò che conteneva prima.
            watches.shrink_to_fit();
        }
        drop(watches);
        // Fuori dal blocco: rilasciare un dispositivo richiede un'attesa.
        drop(owners);
        // Fuori dal blocco: eliminare una capability può risvegliare altri thread.
        let handles = mem::replace(&mut *self.handles.lock(), HandleTable::new(0));
        drop(handles);
        self.leave_ancestors();
        self.ended.store(true, Ordering::SeqCst);
        self.waiters.wake_all();
    }

    pub(crate) fn is_stopping(&self) -> bool {
        self.kill_requested.load(Ordering::Acquire)
    }

    /// Chiede di fermare il processo. Succede al più tardi al prossimo interrupt del timer.
    pub(crate) fn kill(&self) {
        self.kill_requested.store(true, Ordering::Release);
        self.threads
            .lock()
            .iter()
            .for_each(|thread| threads::unpark(*thread));
    }

    /// Come [`Self::kill`], anche per tutti quelli che ne discendono e per quelli che stanno per partire.
    fn kill_with_descendants(&self) {
        self.kill();
        let active: Vec<_> = {
            let mut descendants = self.descendants.lock();
            descendants.are_stopped = true;
            descendants
                .active
                .iter()
                .filter_map(Weak::upgrade)
                .collect()
        };
        // Fuori dal blocco: potrebbe essere l'ultimo a usarli.
        for process in active {
            process.kill();
        }
    }

    /// Antenati di chi parte da questo processo.
    fn lineage(self: &Arc<Self>) -> Vec<Weak<Self>> {
        // Un processo che nessuno usa più non si può fermare: ricordarlo farebbe crescere l'elenco senza fine.
        let in_use = self.ancestors.iter().filter(|old| old.strong_count() > 0);
        let in_use = in_use.take(MAX_ANCESTORS - 1).cloned();
        in_use.chain([Arc::downgrade(self)]).collect()
    }

    /// Vero se nel frattempo un antenato è stato fermato con tutti i suoi.
    fn join_ancestors(self: &Arc<Self>) -> bool {
        let mut are_stopped = false;
        for ancestor in self.ancestors.iter().filter_map(Weak::upgrade) {
            let mut descendants = ancestor.descendants.lock();
            descendants.active.push(Arc::downgrade(self));
            are_stopped |= descendants.are_stopped;
        }
        are_stopped
    }

    fn leave_ancestors(&self) {
        for ancestor in self.ancestors.iter().filter_map(Weak::upgrade) {
            let mut descendants = ancestor.descendants.lock();
            let active = &mut descendants.active;
            active.retain(|process| !ptr::eq(process.as_ptr(), self));
            if active.is_empty() {
                active.shrink_to_fit();
            }
        }
    }

    /// Attende la fine del processo.
    pub(crate) fn wait(&self) -> Outcome {
        // Senza scadenza finisce solo con la fine del processo.
        let _ = wait_for(&[&self.waiters], None, || self.has_ended().then_some(()));
        self.outcome()
    }

    pub(crate) fn waiters(&self) -> &Waiters {
        &self.waiters
    }

    pub(crate) fn has_ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    /// Esito, valido solo dopo la fine.
    fn outcome(&self) -> Outcome {
        self.outcome.lock().unwrap_or(Outcome::Stopped)
    }

    /// Da qui in poi è l'applicazione che l'utente sta usando. Falso se è finito, o se non ha un gruppo proprio: allora
    /// è solo una parte di chi lo ha avviato.
    pub(crate) fn set_focus(&self) -> bool {
        let threads = self.threads.lock();
        let thread = threads.first().copied().filter(|_| self.has_group);
        threads::set_focus(thread);
        thread.is_some()
    }

    /// Assente se il processo è finito.
    pub(crate) fn usage(&self) -> Option<Usage> {
        let budget = self.space.lock().budget()?;
        let processor = if self.has_group {
            // Un thread qualunque: appartengono tutti allo stesso gruppo.
            let thread = *self.threads.lock().first()?;
            threads::used_by_group(thread)?
        } else {
            self.processor_time()
        };
        Some(Usage {
            processor,
            pages: budget.used() as u64,
            limit: budget.limit() as u64,
            processors: threads::processors().0 as u64,
        })
    }

    /// Senza evento toglie soltanto la richiesta precedente.
    fn set_memory_watch(&self, event: Option<Arc<Event>>, low: u64, high: u64) -> Option<()> {
        // Le pagine possono finire prima che il processo termini: il budget allora non c'è più.
        let budget = self.space.lock().budget()?;
        let pages = |number: u64| usize::try_from(number).unwrap_or(usize::MAX);
        let mut watches = MEMORY_WATCHES.lock();
        watches.retain(|watch| watch.process != self.id);
        if let Some(event) = event {
            budget.watch(pages(low), pages(high));
            watches.push(MemoryWatch {
                process: self.id,
                event,
                budget,
            });
        }
        Some(())
    }

    /// Nanosecondi di processore usati dai thread non ancora terminati.
    pub(crate) fn processor_time(&self) -> u64 {
        let threads = self.threads.lock();
        threads.iter().filter_map(|id| threads::used(*id)).sum()
    }

    /// Pagine del kernel presenti nelle tabelle del processo. Serve alle prove.
    pub(crate) fn kernel_pages(&self) -> Vec<(u64, Access)> {
        let mut pages = Vec::new();
        let space = self.space.lock();
        space.visit_kernel_pages(&mut |address, access| pages.push((address, access)));
        pages
    }

    /// Primo byte della memoria aggiunta dal processo, con il suo indirizzo. Serve alle prove di
    /// isolamento.
    pub(crate) fn first_mapped_byte(&self) -> Option<(u64, u8)> {
        let mut byte = [0];
        let result = self.space.lock().read(self.area_start, &mut byte);
        result.ok().map(|()| (self.area_start, byte[0]))
    }
}

/// Processi avviati da questo e ancora attivi, dal meno recente. Serve alle prove.
pub(crate) fn children(process: &Process) -> Vec<Arc<Process>> {
    let handles = process.handles.lock();
    let mut children: Vec<_> = handles
        .objects()
        .filter_map(|object| match object {
            Object::Process(child) if !child.has_ended() => Some(Arc::clone(child)),
            _ => None,
        })
        .collect();
    children.sort_by_key(|child| child.id);
    children
}

/// Chiude il programma corrente con l'esito indicato.
fn finish_current(outcome: Outcome) -> ! {
    threads::with_current_program(|process| process.finish(outcome));
    threads::leave_program()
}

/// Chiamata prima di ogni ritorno a un programma, con gli interrupt disabilitati.
fn on_return(position: Option<Position>) -> Option<Redirection> {
    if threads::with_current_program(|process| process.is_stopping()) {
        finish_current(Outcome::Stopped);
    }
    // Chi conta le pagine può farlo mentre tiene dei blocchi: qui non ce ne sono.
    if CROSSED.load(Ordering::Relaxed) && CROSSED.swap(false, Ordering::SeqCst) {
        let work = Work {
            run: tell_crossed,
            argument: 0,
        };
        if deferred::push(work).is_err() {
            CROSSED.store(true, Ordering::SeqCst);
        }
    }
    // Fuori da questa memoria c'è il programma che ha chiesto l'interruzione: si trova già dove deve.
    let position =
        position.filter(|position| (PLACED_START..PLACED_END).contains(&position.instruction))?;
    threads::interrupt_program(position)
}

/// Prosecuzione di un programma che ha chiamato il kernel di un altro sistema, se l'ha chiesta.
fn on_foreign(position: Position) -> Option<Redirection> {
    if let Some(expected) = nova_hal::FOREIGN_CALL_BYTES {
        threads::redirection()?;
        let mut bytes = [0; 2];
        let result = threads::with_current_program(|process| {
            let mut space = process.space.lock();
            space.read(position.instruction, &mut bytes)
        });
        if result.is_err() || bytes != expected {
            return None;
        }
    }
    threads::redirect(position)
}

/// Istruzione, stack e flag che un programma ha lasciato all'indirizzo indicato, vedere [`nova_abi::RESUME`].
fn on_resume(address: u64) -> Option<Position> {
    let mut words = [[0; 8]; 3];
    let bytes = words.as_flattened_mut();
    threads::with_current_program(|process| process.space.lock().read(address, bytes)).ok()?;
    let [instruction, stack, flags] = words.map(u64::from_le_bytes);
    Some(Position {
        instruction,
        stack,
        flags,
    })
}

/// Gestisce un errore del processore causato da un programma. Se era solo una pagina prenotata, o in comune con
/// un altro processo, il programma riprende; altrimenti termina.
pub(crate) fn on_exception(exception: &Exception) {
    if let Some(address) = exception.missing_page()
        && threads::with_current_program(|process| process.space.lock().on_missing(address))
    {
        return;
    }
    if let Some(address) = exception.refused_write()
        && threads::with_current_program(|process| process.space.lock().on_refused_write(address))
    {
        return;
    }
    let id = threads::with_current_program(|process| process.id);
    println!("Processo {id} terminato: {exception}");
    finish_current(Outcome::Failed(exception.vector()))
}

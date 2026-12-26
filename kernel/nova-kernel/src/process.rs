//! Processi: programmi isolati, eseguiti senza privilegi.
//!
//! Gli invarianti di sicurezza sono in `docs/kernel/processi.md`. In breve: ogni dato che arriva da
//! un programma si controlla, e un suo errore termina solo lui.

use alloc::sync::Arc;
use core::mem;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use nova_capability::{CapabilityError, HandleTable};
use nova_elf::{ElfError, Program};
use nova_hal::{Access, Exception, Lock, PAGE_SIZE};
use nova_scheduler::{Affinity, Class, ThreadId};

use crate::memory::{MemoryError, UserSpace};
use crate::object::{Account, Capability, Object};
use crate::threads::{self, SpawnError};
use crate::wait::{Waiters, wait_for};

mod calls;

const STACK_SIZE: u64 = 64 * 1024;
/// Area in cui un processo può aggiungere memoria.
const AREA_SIZE: u64 = 16 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Uscita volontaria, con un codice.
    Exited(u32),
    /// Errore del processore, con il suo nome.
    Failed(&'static str),
    /// Fermato dal kernel.
    Killed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProcessError {
    Program(ElfError),
    Memory(MemoryError),
    Thread(SpawnError),
    Handle(CapabilityError),
}

impl From<MemoryError> for ProcessError {
    fn from(error: MemoryError) -> Self {
        Self::Memory(error)
    }
}

pub(crate) struct Process {
    id: u64,
    space: Lock<UserSpace>,
    area_start: u64,
    handles: Lock<HandleTable<Object>>,
    account: Arc<Account>,
    thread: Lock<Option<ThreadId>>,
    kill_requested: AtomicBool,
    outcome: Lock<Option<Outcome>>,
    /// Vero quando memoria e handle sono stati restituiti.
    ended: AtomicBool,
    /// Thread che attendono la fine.
    waiters: Waiters,
}

/// Che cosa avviare e con quali risorse.
pub(crate) struct Launch<'a> {
    pub(crate) file: &'a [u8],
    pub(crate) arguments: [u64; 2],
    /// Primo handle del processo, che lo riceve come terzo argomento. Senza, riceve zero.
    pub(crate) capability: Option<Capability>,
    pub(crate) class: Class,
    /// Numero massimo di pagine che il processo può occupare.
    pub(crate) pages: usize,
}

const MAX_OPEN_HANDLES: usize = 64;

pub(crate) fn init() {
    nova_hal::set_user_handlers(calls::handle, on_return);
}

pub(crate) fn spawn(launch: Launch<'_>) -> Result<Arc<Process>, ProcessError> {
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);

    let program = Program::parse(launch.file).map_err(ProcessError::Program)?;
    let base = random_start(0x0010_0000_0000);
    let area = random_start(0x2000_0000_0000);
    let stack_end = random_start(0x7000_0000_0000);

    let mut space = UserSpace::new(area..area + AREA_SIZE, launch.pages)?;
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
    // Sotto lo stack non c'è nulla di mappato: esaurirlo provoca un errore.
    space.map(stack_end - STACK_SIZE, STACK_SIZE, Access::READ_WRITE)?;

    let mut handles = HandleTable::new(MAX_OPEN_HANDLES);
    let handle = match launch.capability {
        Some(capability) => handles.insert(capability).map_err(ProcessError::Handle)?,
        None => 0,
    };
    let process = Arc::new(Process {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        space: Lock::new(space),
        area_start: area,
        handles: Lock::new(handles),
        account: Account::new(),
        thread: Lock::new(None),
        kill_requested: AtomicBool::new(false),
        outcome: Lock::new(None),
        ended: AtomicBool::new(false),
        waiters: Waiters::new(),
    });
    let running = Arc::clone(&process);
    let entry = base + program.entry;
    let [first, second] = launch.arguments;
    let thread = threads::spawn(launch.class, Affinity::ANY, move || {
        // SAFETY: il punto di ingresso è in un segmento eseguibile e lo stack è appena stato
        // mappato, entrambi nella memoria utente del processo.
        unsafe { threads::run_program(&running, entry, stack_end, [first, second, handle]) };
        running.release();
    })
    .map_err(ProcessError::Thread)?;
    *process.thread.lock() = Some(thread.id());
    Ok(process)
}

/// Indirizzo variabile, multiplo di una pagina, entro 1 TiB dall'inizio indicato.
fn random_start(start: u64) -> u64 {
    const PAGES: u64 = 1 << 28;
    start + nova_hal::random_address_bits() % PAGES * PAGE_SIZE
}

impl Process {
    pub(crate) fn root(&self) -> u64 {
        self.space.lock().root()
    }

    fn finish(&self, outcome: Outcome) {
        // Conta il primo esito.
        self.outcome.lock().get_or_insert(outcome);
    }

    /// Restituisce memoria e handle, che altri processi possono attendere.
    fn release(&self) {
        self.space.lock().clear();
        // Fuori dal blocco: eliminare una capability può risvegliare altri thread.
        let handles = mem::replace(&mut *self.handles.lock(), HandleTable::new(0));
        drop(handles);
        self.ended.store(true, Ordering::SeqCst);
        self.waiters.wake_all();
    }

    pub(crate) fn is_stopping(&self) -> bool {
        self.kill_requested.load(Ordering::Acquire)
    }

    /// Chiede di fermare il processo. Succede al più tardi al prossimo interrupt del timer.
    pub(crate) fn kill(&self) {
        self.kill_requested.store(true, Ordering::Release);
        let thread = *self.thread.lock();
        if let Some(thread) = thread {
            threads::unpark(thread);
        }
    }

    /// Attende la fine del processo.
    pub(crate) fn wait(&self) -> Outcome {
        let ended = || self.ended.load(Ordering::SeqCst).then_some(());
        // Senza scadenza finisce solo con la fine del processo.
        let _ = wait_for(&[&self.waiters], None, ended);
        self.outcome.lock().unwrap_or(Outcome::Killed)
    }

    /// Primo byte della memoria aggiunta dal processo, con il suo indirizzo. Serve alle prove di
    /// isolamento.
    pub(crate) fn first_mapped_byte(&self) -> Option<(u64, u8)> {
        let mut byte = [0];
        let result = self.space.lock().read(self.area_start, &mut byte);
        result.ok().map(|()| (self.area_start, byte[0]))
    }
}

/// Chiude il programma corrente con l'esito indicato.
fn finish_current(outcome: Outcome) -> ! {
    threads::with_current_program(|process| process.finish(outcome));
    threads::leave_program()
}

/// Chiamata prima di ogni ritorno a un programma, con gli interrupt disabilitati.
fn on_return() {
    if threads::with_current_program(Process::is_stopping) {
        finish_current(Outcome::Killed);
    }
}

/// Termina il programma che ha causato un errore del processore.
pub(crate) fn on_exception(exception: &Exception) -> ! {
    let id = threads::with_current_program(|process| process.id);
    println!("Processo {id} terminato: {exception}");
    finish_current(Outcome::Failed(exception.name()))
}

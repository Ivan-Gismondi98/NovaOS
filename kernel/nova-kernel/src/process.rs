//! Processi: programmi isolati, eseguiti senza privilegi.
//!
//! Gli invarianti di sicurezza sono in `docs/kernel/processi.md`. In breve: ogni dato che arriva da
//! un programma si controlla, e un suo errore termina solo lui.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use core::time::Duration;

use nova_abi::{Call, CallError, MAX_LOG, encode};
use nova_elf::{ElfError, Program};
use nova_hal::{Access, Exception, Lock, PAGE_SIZE, SystemCall};
use nova_scheduler::{Affinity, Class, ThreadId};

use crate::memory::{MemoryError, UserSpace};
use crate::threads::{self, SpawnError};
use crate::time;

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
    kill_requested: AtomicBool,
    outcome: Lock<Option<Outcome>>,
}

/// Processo avviato. Eliminare questo valore non lo ferma.
pub(crate) struct Handle {
    process: Arc<Process>,
    thread: threads::Handle,
}

impl Handle {
    /// Primo byte della memoria aggiunta dal processo, con il suo indirizzo. Serve alle prove di
    /// isolamento.
    pub(crate) fn first_mapped_byte(&self) -> Option<(u64, u8)> {
        let address = self.process.area_start;
        let mut byte = [0];
        let result = self.process.space.lock().read(address, &mut byte);
        result.ok().map(|()| (address, byte[0]))
    }

    /// Chiede di fermare il processo. Succede al più tardi al prossimo interrupt del timer.
    pub(crate) fn kill(&self) {
        self.process.kill_requested.store(true, Ordering::Release);
        threads::unpark(self.thread.id());
    }

    /// Attende la fine del processo.
    pub(crate) fn wait(self) -> Outcome {
        self.thread.join();
        // Il thread imposta sempre un esito prima di terminare.
        self.process.outcome.lock().unwrap_or(Outcome::Killed)
    }
}

pub(crate) fn init() {
    nova_hal::set_user_handlers(on_call, on_return);
}

/// Avvia un programma. `limit` è il numero massimo di pagine che può occupare.
pub(crate) fn spawn(
    file: &[u8],
    arguments: [u64; 2],
    class: Class,
    limit: usize,
) -> Result<Handle, ProcessError> {
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);

    let program = Program::parse(file).map_err(ProcessError::Program)?;
    let base = random_start(0x0010_0000_0000);
    let area = random_start(0x2000_0000_0000);
    let stack_end = random_start(0x7000_0000_0000);

    let mut space = UserSpace::new(area..area + AREA_SIZE, limit)?;
    for segment in program.segments() {
        let access = Access {
            write: segment.write,
            execute: segment.execute,
            ..Access::READ
        };
        space.map(base + segment.address, segment.size, access)?;
        space.write(base + segment.address, segment.data)?;
    }
    for (target, addend) in program.relocations() {
        let value = base.wrapping_add(addend);
        space.write(base + target, &value.to_le_bytes())?;
    }
    // Sotto lo stack non c'è nulla di mappato: esaurirlo provoca un errore.
    space.map(stack_end - STACK_SIZE, STACK_SIZE, Access::READ_WRITE)?;

    let process = Arc::new(Process {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        space: Lock::new(space),
        area_start: area,
        kill_requested: AtomicBool::new(false),
        outcome: Lock::new(None),
    });
    let running = Arc::clone(&process);
    let entry = base + program.entry;
    let thread = threads::spawn(class, Affinity::ANY, move || {
        // SAFETY: il punto di ingresso è in un segmento eseguibile e lo stack è appena stato
        // mappato, entrambi nella memoria utente del processo.
        unsafe { threads::run_program(&running, entry, stack_end, arguments) };
    })
    .map_err(ProcessError::Thread)?;
    Ok(Handle { process, thread })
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

    fn kill_requested(&self) -> bool {
        self.kill_requested.load(Ordering::Acquire)
    }
}

/// Chiude il programma corrente con l'esito indicato.
fn finish_current(outcome: Outcome) -> ! {
    threads::with_current_program(|process| process.finish(outcome));
    threads::leave_program()
}

/// Chiamata prima di ogni ritorno a un programma, con gli interrupt disabilitati.
fn on_return() {
    if threads::with_current_program(Process::kill_requested) {
        finish_current(Outcome::Killed);
    }
}

/// Termina il programma che ha causato un errore del processore.
pub(crate) fn on_exception(exception: &Exception) -> ! {
    let id = threads::with_current_program(|process| process.id);
    println!("Processo {id} terminato: {exception}");
    finish_current(Outcome::Failed(exception.name()))
}

fn on_call(call: SystemCall) -> u64 {
    // Una chiamata può durare a lungo: gli altri thread devono poter girare.
    nova_hal::enable_interrupts();
    let [first, second, _] = call.arguments;
    let result = match Call::from_number(call.number) {
        Some(Call::Exit) => finish_current(Outcome::Exited(first as u32)),
        Some(Call::Log) => log(first, second),
        Some(Call::Yield) => {
            threads::yield_now();
            Ok(0)
        }
        Some(Call::Sleep) => sleep(Duration::from_nanos(first)),
        Some(Call::Now) => Ok(time::now_nanos()),
        Some(Call::Map) => threads::with_current_program(|process| {
            process
                .space
                .lock()
                .add(first)
                .map_err(|error| match error {
                    MemoryError::Range(nova_memory::RangeError::Invalid) => CallError::Argument,
                    _ => CallError::Memory,
                })
        }),
        Some(Call::Unmap) => threads::with_current_program(|process| {
            let result = process.space.lock().remove(first, second);
            result.map(|()| 0).map_err(|_| CallError::Address)
        }),
        None => Err(CallError::UnknownCall),
    };
    encode(result)
}

fn log(address: u64, length: u64) -> Result<u64, CallError> {
    let mut buffer = [0; MAX_LOG];
    let text = usize::try_from(length)
        .ok()
        .and_then(|length| buffer.get_mut(..length))
        .ok_or(CallError::Argument)?;
    threads::with_current_program(|process| {
        process
            .space
            .lock()
            .read(address, text)
            .map_err(|_| CallError::Address)?;
        let text = core::str::from_utf8(text).map_err(|_| CallError::Argument)?;
        // Un programma non deve poter imitare altre righe o comandare il terminale.
        if text.chars().any(char::is_control) {
            return Err(CallError::Argument);
        }
        println!("[processo {}] {text}", process.id);
        Ok(0)
    })
}

/// Sospende il programma, finché non finisce il tempo o il kernel non lo ferma.
fn sleep(delay: Duration) -> Result<u64, CallError> {
    let end = time::now().saturating_add(delay);
    let thread: ThreadId = threads::current();
    let timer = time::wake_after(delay, thread).map_err(|_| CallError::Busy)?;
    while time::now() < end && !threads::with_current_program(Process::kill_requested) {
        threads::park();
    }
    time::cancel(timer);
    Ok(0)
}

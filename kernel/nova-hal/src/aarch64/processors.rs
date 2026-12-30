//! Dati di ogni processore.

use core::arch::asm;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use super::{exceptions, interrupts, read_register};
use crate::{ControllerId, MAX_PROCESSORS, Topology};

const EMERGENCY_STACK: usize = 16 * 1024;

/// Dati di un processore, indicati dal registro `TPIDR_EL1`, che i programmi non possono leggere.
#[repr(C, align(16))]
pub struct ProcessorTables {
    /// Fine di `emergency`. Lo legge il codice di ingresso delle eccezioni.
    pub(super) emergency_top: u64,
    /// Come cancellare la cronologia dei salti, vedere [`super::defenses`]. Lo legge l'ingresso dai programmi.
    pub(super) history: u64,
    /// Il firmware scarta le previsioni al cambio di programma.
    pub(super) forgets_predictions: bool,
    index: usize,
    /// Usato dalle eccezioni quando lo stack del kernel è esaurito.
    emergency: [u8; EMERGENCY_STACK],
}

struct First(UnsafeCell<ProcessorTables>);

// SAFETY: `load_first` vi scrive una volta sola; poi lo usa soltanto il primo processore.
unsafe impl Sync for First {}

static FIRST: First = First(UnsafeCell::new(ProcessorTables {
    emergency_top: 0,
    history: 0,
    forgets_predictions: false,
    index: 0,
    emergency: [0; EMERGENCY_STACK],
}));

/// Identificativo di ogni processore, vedere [`current_id`].
static CONTROLLERS: [AtomicU32; MAX_PROCESSORS] = [const { AtomicU32::new(0) }; MAX_PROCESSORS];

static STOPPING: AtomicBool = AtomicBool::new(false);

/// Un bit per ogni processore attivo.
static ONLINE: AtomicU64 = AtomicU64::new(0);
const _: () = assert!(MAX_PROCESSORS <= u64::BITS as usize);

/// # Safety
///
/// Va chiamata una sola volta, dal primo processore.
pub(super) unsafe fn load_first() {
    // SAFETY: garantito da chi chiama.
    unsafe { load(FIRST.0.get(), 0) };
}

/// # Safety
///
/// `tables` deve restare valido per sempre ed essere riservato al processore corrente.
unsafe fn load(tables: *mut ProcessorTables, index: usize) {
    // SAFETY: garantito da chi chiama. Il registro è riservato al kernel.
    unsafe {
        (*tables).index = index;
        (*tables).emergency_top = (&raw const (*tables).emergency).add(1).addr() as u64;
        asm!("msr tpidr_el1, {}", "isb", in(reg) tables, options(nostack, preserves_flags));
    }
}

/// Numero del processore corrente, da zero. Vale solo dopo la preparazione del processore.
#[must_use]
pub fn processor_index() -> usize {
    // SAFETY: l'indirizzo è valido per sempre e l'indice non cambia più.
    unsafe { (*current()).index }
}

/// Dati del processore corrente, scritti da [`load`].
pub(super) fn current() -> *mut ProcessorTables {
    read_register!("tpidr_el1") as *mut ProcessorTables
}

/// Numero di processori attivi.
#[must_use]
pub fn online_processors() -> usize {
    ONLINE.load(Ordering::Relaxed).count_ones() as usize
}

#[must_use]
pub fn is_online(index: usize) -> bool {
    index < MAX_PROCESSORS && ONLINE.load(Ordering::SeqCst) >> index & 1 != 0
}

/// Fa scartare a tutti i processori le traduzioni degli indirizzi memorizzate. Su ARM64 basta un'istruzione, che li
/// raggiunge tutti e ne attende la fine.
pub fn flush_all_processors() {
    // SAFETY: scarta soltanto traduzioni memorizzate.
    unsafe {
        asm!(
            "dsb ishst",
            "tlbi vmalle1is",
            "dsb ish",
            "isb",
            options(nostack, preserves_flags)
        );
    }
}

/// Chiamata da un processore che attende un blocco, con gli interrupt disabilitati: può essere quello a cui è stato chiesto di
/// fermarsi. Le traduzioni non richiedono risposte, vedere [`flush_all_processors`].
pub(crate) fn serve_requests() {
    stop_if_requested();
}

pub(super) fn stop_if_requested() {
    if STOPPING.load(Ordering::Relaxed) {
        super::halt();
    }
}

/// Dichiara attivo il processore corrente: da qui in poi riceve i messaggi degli altri.
pub(super) fn set_online() {
    let index = processor_index();
    CONTROLLERS[index].store(current_id(), Ordering::Relaxed);
    ONLINE.fetch_or(1 << index, Ordering::SeqCst);
}

/// I quattro numeri che identificano il processore corrente, uno per byte.
pub(super) fn current_id() -> u32 {
    let id = read_register!("mpidr_el1");
    ((id >> 32 & 0xff) << 24 | id & 0xff_ffff) as u32
}

/// Tutti i valori sono validi.
pub(crate) fn is_controller(_id: u32) -> bool {
    true
}

/// Identificativo di un processore già preparato.
#[must_use]
pub fn controller_of(index: usize) -> ControllerId {
    ControllerId(CONTROLLERS[index].load(Ordering::Relaxed))
}

/// Invia [`crate::Interrupt::Wake`] a un processore attivo, anche a quello corrente. Se il
/// destinatario ha gli interrupt disabilitati, lo riceve appena li abilita.
pub fn wake_processor(index: usize) {
    if is_online(index) {
        interrupts::send(controller_of(index), interrupts::WAKE);
    }
}

/// Ferma gli altri processori. Da usare solo dopo un errore da cui il kernel non può riprendere, o prima dello
/// spegnimento.
///
/// ARM64 non ha un interrupt non mascherabile su ogni processore: uno che tiene gli interrupt disabilitati senza
/// attendere un blocco si ferma solo quando li riabilita.
pub fn stop_other_processors() {
    let others = ONLINE.load(Ordering::SeqCst) & !(1 << processor_index());
    if others == 0 || STOPPING.swap(true, Ordering::SeqCst) {
        return;
    }
    for index in (0..MAX_PROCESSORS).filter(|index| others & (1 << index) != 0) {
        interrupts::send(controller_of(index), interrupts::STOP);
    }
}

/// Prepara un processore avviato con [`super::start_processor`] e lo dichiara attivo.
///
/// # Safety
///
/// Va chiamata una sola volta dal nuovo processore, dopo [`super::init_interrupts`] sul primo, con gli
/// interrupt disabilitati. `tables` deve restare valido per sempre ed essere riservato a questo
/// processore, `index` deve essere diverso da quello di ogni altro.
pub unsafe fn init_processor(tables: *mut ProcessorTables, index: usize) {
    assert!(index < MAX_PROCESSORS, "troppi processori");
    // SAFETY: garantito da chi chiama. I dati del processore servono alle eccezioni, quindi vengono prima.
    unsafe {
        load(tables, index);
        exceptions::load_table();
    }
    super::enable_protections();
    // SAFETY: garantito da chi chiama. Le tabelle sono quelle del processore che ha avviato questo.
    unsafe { super::enable_defenses() };
    if let Err(error) = interrupts::init_processor() {
        panic!("interrupt del processore {index}: {error:?}");
    }
    set_online();
}

/// Posizione del processore corrente nel computer, dedotta dal suo identificativo. ARM64 descrive le cache condivise e i
/// core più lenti solo nelle tabelle del firmware, che il kernel non legge ancora: qui valgono per tutti lo stesso
/// gruppo e la stessa velocità.
#[must_use]
pub fn topology() -> Topology {
    /// Il primo numero distingue i processori dello stesso core.
    const SHARES_CORE: u64 = 1 << 24;
    let id = current_id();
    let shares = read_register!("mpidr_el1") & SHARES_CORE != 0;
    Topology {
        core: if shares { id >> 8 } else { id },
        cache: 0,
        is_efficient: false,
    }
}

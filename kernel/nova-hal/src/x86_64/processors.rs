//! Processori attivi e messaggi tra loro.

use core::arch::asm;
use core::hint;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use super::segments::INDEX_SELECTOR;
use super::{halt, interrupts};
use crate::{ControllerId, MAX_PROCESSORS, disable_interrupts, restore_interrupts};

/// Un bit per ogni processore attivo.
static ONLINE: AtomicU64 = AtomicU64::new(0);
const _: () = assert!(MAX_PROCESSORS <= u64::BITS as usize);
/// Identificativo del controller degli interrupt di ogni processore.
static CONTROLLERS: [AtomicU32; MAX_PROCESSORS] = [const { AtomicU32::new(0) }; MAX_PROCESSORS];

/// Numero dell'ultima richiesta di scartare le traduzioni degli indirizzi.
static REQUESTED: AtomicU64 = AtomicU64::new(0);
/// Ultima richiesta eseguita da ogni processore.
static COMPLETED: [AtomicU64; MAX_PROCESSORS] = [const { AtomicU64::new(0) }; MAX_PROCESSORS];

static STOPPING: AtomicBool = AtomicBool::new(false);

/// Numero del processore corrente, da zero. Vale solo dopo la preparazione del processore.
///
/// Il numero è il limite di un segmento riservato al kernel. Così non serve il registro GS, che il
/// codice utente può modificare.
#[must_use]
pub fn processor_index() -> usize {
    let index: u64;
    // SAFETY: legge soltanto la tabella dei segmenti, caricata dalla preparazione del processore.
    unsafe {
        asm!(
            "lsl {index}, {selector}",
            index = out(reg) index,
            selector = in(reg) u64::from(INDEX_SELECTOR),
            options(nostack, readonly)
        );
    }
    index as usize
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

/// Dichiara attivo il processore corrente: da qui in poi riceve i messaggi degli altri.
pub(super) fn set_online() {
    let index = processor_index();
    CONTROLLERS[index].store(interrupts::controller_id().get(), Ordering::Relaxed);
    ONLINE.fetch_or(1 << index, Ordering::SeqCst);
    // Una richiesta precedente può non averlo raggiunto.
    serve_requests();
    flush_local();
}

/// Dichiara fermo il processore corrente: nessuno gli invia più messaggi.
pub(super) fn set_offline() {
    ONLINE.fetch_and(!(1 << processor_index()), Ordering::SeqCst);
}

/// Identificativo con cui riavviare un processore già preparato.
#[must_use]
pub fn controller_of(index: usize) -> ControllerId {
    ControllerId(CONTROLLERS[index].load(Ordering::Relaxed))
}

/// Il controller usa identificativi da 8 bit. Il valore 255 indica tutti i processori insieme.
pub(crate) fn is_controller(id: u32) -> bool {
    id < 0xff
}

fn others() -> impl Iterator<Item = usize> + Clone {
    let online = ONLINE.load(Ordering::SeqCst) & !(1 << processor_index());
    (0..MAX_PROCESSORS).filter(move |index| online & (1 << index) != 0)
}

/// Invia [`crate::Interrupt::Wake`] a un processore attivo, anche a quello corrente. Se il
/// destinatario ha gli interrupt disabilitati, lo riceve appena li abilita.
pub fn wake_processor(index: usize) {
    if is_online(index) {
        interrupts::send(controller_of(index), u32::from(interrupts::WAKE));
    }
}

/// Fa scartare a tutti i processori le traduzioni degli indirizzi memorizzate e attende che lo
/// abbiano fatto. Serve dopo aver tolto una mappa o un permesso, prima di riusare la memoria.
///
/// Gli altri rispondono a un interrupt oppure mentre attendono un blocco. Perciò un processore non
/// deve mai attendere a lungo con gli interrupt disabilitati, se non dentro [`crate::Lock`]. Chi la chiama
/// con gli interrupt abilitati li riceve anche durante l'attesa, e nel frattempo può cambiare processore.
pub fn flush_all_processors() {
    let enabled = disable_interrupts();
    flush_local();
    let request = REQUESTED.fetch_add(1, Ordering::SeqCst) + 1;
    let others = others();
    for index in others.clone() {
        interrupts::send(controller_of(index), u32::from(interrupts::FLUSH));
    }
    restore_interrupts(enabled);
    for index in others {
        // Un processore che si ferma non risponde, e scarta tutto quando torna attivo.
        while COMPLETED[index].load(Ordering::Acquire) < request && is_online(index) {
            if !enabled {
                // Un altro processore può attendere questo nello stesso momento.
                serve_requests();
            }
            hint::spin_loop();
        }
    }
}

/// Esegue le richieste degli altri processori. Va chiamata con gli interrupt disabilitati.
pub(crate) fn serve_requests() {
    let request = REQUESTED.load(Ordering::SeqCst);
    // Prima della prima richiesta il numero del processore può non essere ancora disponibile.
    if request == 0 {
        return;
    }
    let completed = &COMPLETED[processor_index()];
    if completed.load(Ordering::Relaxed) < request {
        flush_local();
        completed.store(request, Ordering::Release);
    }
}

/// Scarta tutte le traduzioni del processore corrente: il kernel non usa pagine globali.
fn flush_local() {
    // SAFETY: ricarica le stesse tabelle di pagina.
    unsafe { asm!("mov {0}, cr3", "mov cr3, {0}", out(reg) _, options(nostack, preserves_flags)) };
}

/// Ferma per sempre gli altri processori, anche se hanno gli interrupt disabilitati. Da usare solo
/// dopo un errore da cui il kernel non può riprendere.
pub fn stop_other_processors() {
    const NON_MASKABLE: u32 = 0b100 << 8;
    let online = ONLINE.load(Ordering::SeqCst);
    // Con un solo processore il numero di quello corrente può non essere disponibile.
    if online.count_ones() < 2 || STOPPING.swap(true, Ordering::SeqCst) {
        return;
    }
    for index in others() {
        interrupts::send(controller_of(index), NON_MASKABLE);
    }
}

/// Chiamata per ogni interrupt non mascherabile: si ferma se lo ha chiesto un altro processore.
pub(super) fn stop_if_requested() {
    if STOPPING.load(Ordering::SeqCst) {
        halt();
    }
}

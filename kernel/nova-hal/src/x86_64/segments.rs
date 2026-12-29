//! Segmenti, stack separati per gli errori gravi e dati per l'ingresso nel kernel.
//!
//! A 64 bit i segmenti contano poco, ma il processore richiede un descrittore per il codice e uno
//! per la struttura TSS, che contiene gli indirizzi degli stack usati a ogni ingresso.
//!
//! Tutto ciò che serve a entrare nel kernel sta in una sola pagina per processore, [`EntryPage`]: è
//! l'unica memoria scrivibile del kernel presente nelle tabelle dei programmi, quando sono separate.
//! Un programma esposto a Meltdown potrebbe leggerla, perciò non contiene mai dati di altri.

use core::arch::asm;
use core::cell::UnsafeCell;
use core::mem::offset_of;
use core::ops::BitOrAssign;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::{MAX_PROCESSORS, PAGE_SIZE};

pub(super) const CODE_SELECTOR: u16 = 0x08;
pub(super) const DATA_SELECTOR: u16 = 0x10;
/// Segmenti del codice utente, con il livello di privilegio 3 nei due bit bassi.
pub(super) const USER_DATA_SELECTOR: u16 = 0x18 | 3;
pub(super) const USER_CODE_SELECTOR: u16 = 0x20 | 3;
/// Non descrive memoria: il suo limite è il numero del processore.
pub(super) const INDEX_SELECTOR: u16 = 0x28;
const TSS_SELECTOR: u16 = 0x30;

/// Codice a 64 bit e dati, entrambi per il solo kernel.
const CODE_DESCRIPTOR: u64 = 0x00af_9a00_0000_ffff;
const DATA_DESCRIPTOR: u64 = 0x00cf_9200_0000_ffff;
const USER_DATA_DESCRIPTOR: u64 = 0x00cf_f200_0000_ffff;
const USER_CODE_DESCRIPTOR: u64 = 0x00af_fa00_0000_ffff;
/// Dati in sola lettura per il solo kernel, limite in byte.
const INDEX_DESCRIPTOR: u64 = 0x0040_9000_0000_0000;
const DESCRIPTORS: usize = 8;

/// Stack separato, numerato come nelle voci delle eccezioni. Serve quando quello in uso potrebbe
/// non essere valido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FaultStack {
    DoubleFault = 1,
    NonMaskable = 2,
    MachineCheck = 3,
}

const STACK_COUNT: usize = 3;
const STACK_SIZE: usize = 16 * 1024;

#[repr(C, align(16))]
struct Stack([u8; STACK_SIZE]);

#[repr(C, packed(4))]
struct TaskState {
    reserved0: u32,
    privilege_stacks: [u64; 3],
    reserved1: u64,
    fault_stacks: [u64; 7],
    reserved2: u64,
    reserved3: u16,
    /// Oltre la fine della struttura: nessuna porta di I/O concessa al codice utente.
    io_map: u16,
}

const TSS_LIMIT: u16 = 103;
const _: () = assert!(size_of::<TaskState>() == TSS_LIMIT as usize + 1);

/// Stack su cui il processore passa per un errore grave, prima di quello vero: basta ai registri.
const FAULT_ENTRY_SIZE: usize = 256;

#[repr(C, align(16))]
struct FaultEntry {
    space: [u8; FAULT_ENTRY_SIZE - 16],
    /// Fine dello stack vero, subito sopra i registri salvati.
    stack: u64,
    padding: u64,
}

/// Che cosa deve fare il codice di ingresso, oltre a cambiare stack e tabelle.
#[derive(Clone, Copy)]
pub(super) struct EntryActions(u32);

impl EntryActions {
    pub(super) const NONE: Self = Self(0);
    /// Scrivere il registro di controllo della speculazione, all'ingresso e all'uscita.
    pub(super) const CONTROL: Self = Self(1 << 0);
    /// Scartare le previsioni a ogni ingresso.
    pub(super) const BARRIER: Self = Self(1 << 1);
    /// Cancellare la cronologia dei salti a ogni ingresso.
    pub(super) const HISTORY: Self = Self(1 << 2);
    /// Cancellare i dati rimasti nei buffer del processore a ogni uscita.
    pub(super) const BUFFERS: Self = Self(1 << 3);

    pub(super) const fn bits(self) -> u32 {
        self.0
    }
}

impl BitOrAssign for EntryActions {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

/// Dati di un processore usati dal codice di ingresso, che ne trova l'inizio arrotondando il
/// puntatore dello stack. Lo stack di ingresso occupa la fine della pagina.
#[repr(C, align(4096))]
pub(super) struct EntryPage {
    /// Tabelle di pagina del kernel, zero se quelle dei programmi lo comprendono.
    kernel_root: u64,
    /// Tabelle del programma da riprendere.
    user_root: u64,
    /// Stack del kernel del thread corrente.
    kernel_stack: u64,
    actions: u32,
    kernel_control: u32,
    user_control: u32,
    descriptors: [u64; DESCRIPTORS],
    task: TaskState,
    faults: [FaultEntry; STACK_COUNT],
    stack: [u8; ENTRY_STACK_SIZE],
}

const ENTRY_STACK_SIZE: usize = 1024;
/// Registri messi sullo stack di ingresso.
pub(super) const ENTRY_WORDS: usize = 11;

pub(super) const KERNEL_ROOT: usize = offset_of!(EntryPage, kernel_root);
pub(super) const USER_ROOT: usize = offset_of!(EntryPage, user_root);
pub(super) const KERNEL_STACK: usize = offset_of!(EntryPage, kernel_stack);
pub(super) const ACTIONS: usize = offset_of!(EntryPage, actions);
pub(super) const KERNEL_CONTROL: usize = offset_of!(EntryPage, kernel_control);
pub(super) const USER_CONTROL: usize = offset_of!(EntryPage, user_control);

const _: () = assert!(size_of::<EntryPage>() == PAGE_SIZE as usize);
const _: () = assert!(ENTRY_WORDS * 8 <= ENTRY_STACK_SIZE);

/// Memoria richiesta da ogni processore: dati di ingresso e stack separati. Un contenuto nullo
/// è valido.
#[repr(C)]
pub struct ProcessorTables {
    entry: EntryPage,
    stacks: [Stack; STACK_COUNT],
}

struct FirstTables(UnsafeCell<ProcessorTables>);

// SAFETY: le tabelle si modificano solo in `load`, chiamata una volta; poi le legge il processore.
unsafe impl Sync for FirstTables {}

// SAFETY: per queste strutture, fatte di soli interi, un contenuto nullo è valido.
static FIRST: FirstTables = FirstTables(UnsafeCell::new(unsafe { core::mem::zeroed() }));

/// Operando delle istruzioni che caricano una tabella del processore.
#[repr(C, packed)]
pub(super) struct TablePointer {
    pub(super) limit: u16,
    pub(super) base: u64,
}

/// Prepara il primo processore.
///
/// # Safety
///
/// Va chiamata una sola volta, nel kernel, con gli interrupt disabilitati e un solo processore.
pub(super) unsafe fn load_first() {
    // SAFETY: le tabelle sono statiche e questa è l'unica chiamata che le usa.
    unsafe { load(FIRST.0.get(), 0) };
}

/// Prepara il processore corrente, a cui assegna il numero `index`.
///
/// # Safety
///
/// `tables` deve essere valido per sempre e riservato a questo processore. Gli interrupt devono
/// essere disabilitati.
pub(super) unsafe fn load(tables: *mut ProcessorTables, index: usize) {
    // SAFETY: per contratto nessun altro accede alle tabelle, che sono statiche e quindi restano
    // valide per il processore. I selettori indicano i descrittori appena scritti.
    unsafe {
        let entry = &raw mut (*tables).entry;
        for index in 0..STACK_COUNT {
            // Lo stack cresce verso il basso: si indica il primo indirizzo dopo la fine.
            let top = (&raw const (*tables).stacks[index]).add(1).addr() as u64;
            let fault = &raw mut (*entry).faults[index].stack;
            fault.write(top);
            (&raw mut (*entry).task.fault_stacks[index]).write_unaligned(fault.addr() as u64);
        }
        let end = entry.add(1).addr() as u64;
        (&raw mut (*entry).task.privilege_stacks[0]).write_unaligned(end);
        (*entry).task.io_map = TSS_LIMIT + 1;
        let [task_low, task_high] = task_descriptor((&raw const (*entry).task).addr() as u64);
        (*entry).descriptors = [
            0,
            CODE_DESCRIPTOR,
            DATA_DESCRIPTOR,
            USER_DATA_DESCRIPTOR,
            USER_CODE_DESCRIPTOR,
            INDEX_DESCRIPTOR | index as u64,
            task_low,
            task_high,
        ];

        let pointer = TablePointer {
            limit: (size_of::<[u64; DESCRIPTORS]>() - 1) as u16,
            base: (&raw const (*entry).descriptors).addr() as u64,
        };
        asm!(
            "lgdt [{pointer}]",
            // Il selettore del codice cambia solo con un salto tra segmenti.
            "push {code}",
            "lea {scratch}, [rip + 2f]",
            "push {scratch}",
            "retfq",
            "2:",
            "mov ds, {data:x}",
            "mov es, {data:x}",
            "mov ss, {data:x}",
            "mov fs, {zero:x}",
            "mov gs, {zero:x}",
            "ltr {task:x}",
            pointer = in(reg) &raw const pointer,
            code = const CODE_SELECTOR,
            scratch = out(reg) _,
            data = in(reg) DATA_SELECTOR,
            zero = in(reg) 0_u16,
            task = in(reg) TSS_SELECTOR,
        );
        ENTRY_PAGES[index].store(entry, Ordering::Release);
    }
}

/// Dati di ingresso di ogni processore preparato.
pub(super) static ENTRY_PAGES: [AtomicPtr<EntryPage>; MAX_PROCESSORS] =
    [const { AtomicPtr::new(ptr::null_mut()) }; MAX_PROCESSORS];

/// Indirizzi delle pagine di ingresso dei processori preparati finora.
pub(super) fn entry_pages() -> impl Iterator<Item = u64> {
    ENTRY_PAGES
        .iter()
        .map(|page| page.load(Ordering::Acquire).addr() as u64)
        .filter(|address| *address != 0)
}

/// Tabelle con cui è già stato preparato il processore `index`.
///
/// # Panics
///
/// Se non lo è mai stato.
pub(super) fn registered(index: usize) -> *mut ProcessorTables {
    let entry = ENTRY_PAGES[index].load(Ordering::Acquire);
    assert!(!entry.is_null(), "processore mai preparato");
    // La pagina di ingresso è il primo campo.
    entry.cast()
}

fn current_entry() -> *mut EntryPage {
    let entry = ENTRY_PAGES[super::processor_index()].load(Ordering::Acquire);
    assert!(!entry.is_null(), "processore non ancora preparato");
    entry
}

/// Prepara il codice di ingresso del processore corrente. Con `separate` passerà a ogni ingresso alle
/// tabelle di pagina attive adesso. `controls` sono i valori del registro di controllo della
/// speculazione nel kernel e nei programmi.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati. Con `separate` le tabelle attive devono restare per
/// sempre quelle del kernel. Se `actions` richiede un registro, il processore deve averlo.
pub(super) unsafe fn configure_entry(separate: bool, actions: EntryActions, controls: [u32; 2]) {
    let root: u64;
    // SAFETY: legge soltanto un registro di controllo.
    unsafe { asm!("mov {}, cr3", out(reg) root, options(nomem, nostack, preserves_flags)) };
    let entry = current_entry();
    // SAFETY: `load` ha registrato la pagina di questo processore, valida per sempre; con gli
    // interrupt disabilitati nessun altro la usa.
    unsafe {
        (*entry).kernel_root = if separate { root } else { 0 };
        (*entry).actions = actions.bits();
        [(*entry).kernel_control, (*entry).user_control] = controls;
    }
}

pub(super) fn kernel_control() -> u32 {
    // SAFETY: il valore cambia solo durante la preparazione di questo processore.
    unsafe { (*current_entry()).kernel_control }
}

/// Stabilisce lo stack su cui il codice di ingresso passa quando interrompe codice utente.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati. Lo stack sotto `top` deve essere libero e restare
/// valido finché questo processore può eseguire codice utente.
pub(super) unsafe fn set_kernel_stack(top: u64) {
    // SAFETY: come in `configure_entry`. L'allineamento è quello richiesto dalle chiamate.
    unsafe { (*current_entry()).kernel_stack = top & !15 };
}

/// Stabilisce le tabelle di pagina del programma da riprendere.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati. Le tabelle devono esistere finché restano indicate qui e
/// comprendere il codice e i dati di ingresso.
pub(super) unsafe fn set_user_root(root: u64) {
    // SAFETY: come in `configure_entry`.
    unsafe { (*current_entry()).user_root = root };
}

/// Descrittore di 16 byte della struttura TSS.
fn task_descriptor(base: u64) -> [u64; 2] {
    /// Presente, tipo "TSS a 64 bit disponibile".
    const AVAILABLE_TSS: u64 = 0x89;
    let low = u64::from(TSS_LIMIT)
        | (base & 0x00ff_ffff) << 16
        | AVAILABLE_TSS << 40
        | (base >> 24 & 0xff) << 56;
    [low, base >> 32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_descriptor_splits_the_address() {
        assert_eq!(
            task_descriptor(0x1122_3344_5566_7788),
            [0x5500_8966_7788_0067, 0x1122_3344]
        );
    }
}

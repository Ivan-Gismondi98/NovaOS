//! Segmenti e stack separati per gli errori gravi.
//!
//! A 64 bit i segmenti contano poco, ma il processore richiede un descrittore per il codice e uno
//! per la struttura TSS, che contiene gli indirizzi degli stack separati.

use core::arch::asm;
use core::cell::UnsafeCell;

use super::processors::{self, LocalData};

pub(super) const CODE_SELECTOR: u16 = 0x08;
const DATA_SELECTOR: u16 = 0x10;
const TSS_SELECTOR: u16 = 0x18;

/// Codice a 64 bit e dati, entrambi per il solo kernel.
const CODE_DESCRIPTOR: u64 = 0x00af_9a00_0000_ffff;
const DATA_DESCRIPTOR: u64 = 0x00cf_9200_0000_ffff;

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

/// Memoria richiesta da ogni processore: segmenti, stack separati e dati propri. Un contenuto nullo
/// è valido.
pub struct ProcessorTables {
    local: LocalData,
    descriptors: [u64; 5],
    task: TaskState,
    stacks: [Stack; STACK_COUNT],
}

struct FirstTables(UnsafeCell<ProcessorTables>);

// SAFETY: le tabelle si modificano solo in `load`, chiamata una volta; poi le legge il processore.
unsafe impl Sync for FirstTables {}

static FIRST: FirstTables = FirstTables(UnsafeCell::new(ProcessorTables {
    local: LocalData { index: 0 },
    descriptors: [0; 5],
    task: TaskState {
        reserved0: 0,
        privilege_stacks: [0; 3],
        reserved1: 0,
        fault_stacks: [0; 7],
        reserved2: 0,
        reserved3: 0,
        io_map: 0,
    },
    stacks: [const { Stack([0; STACK_SIZE]) }; STACK_COUNT],
}));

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
        for index in 0..STACK_COUNT {
            // Lo stack cresce verso il basso: si indica il primo indirizzo dopo la fine.
            let top = (&raw const (*tables).stacks[index]).add(1).addr();
            (&raw mut (*tables).task.fault_stacks[index]).write_unaligned(top as u64);
        }
        (*tables).task.io_map = TSS_LIMIT + 1;
        let [task_low, task_high] = task_descriptor((&raw const (*tables).task).addr() as u64);
        (*tables).descriptors = [0, CODE_DESCRIPTOR, DATA_DESCRIPTOR, task_low, task_high];

        let pointer = TablePointer {
            limit: 5 * 8 - 1,
            base: (&raw const (*tables).descriptors).addr() as u64,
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
        // Dopo i segmenti, perché caricare GS ne azzera la base.
        (*tables).local.index = index as u64;
        processors::set_local_data(&raw const (*tables).local);
    }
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

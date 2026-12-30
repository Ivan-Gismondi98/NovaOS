//! Difese dagli attacchi basati sull'esecuzione speculativa e limiti dei programmi, su ogni processore.
//!
//! [`choose`] ricava le difese da ciò che il processore e il firmware dichiarano, [`enable_defenses`] le prepara e il
//! codice di ingresso in `exceptions.rs` le applica a ogni passaggio tra programmi e kernel.

use core::arch::asm;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use super::processors::{self, ProcessorTables};
use super::{AddressSpace, firmware, read_register};
use crate::speculation::{Defenses, History, Predictions, Processor, choose};
use crate::{Access, PAGE_SIZE};

/// Come il codice di ingresso cancella la cronologia: zero se non serve, un numero di salti sotto [`CLEAR_HISTORY`],
/// oppure uno di questi bit.
pub(super) const CLEAR_HISTORY: u32 = 8;
pub(super) const CALL_HYPERVISOR: u32 = 9;
pub(super) const CALL_SECURE_MONITOR: u32 = 10;

/// Radici della metà superiore, con il numero che distingue le traduzioni: del kernel e dei programmi. Valgono zero se
/// le tabelle non sono separate.
///
/// Sta anche nelle tabelle dei programmi, perciò occupa una pagina intera.
#[repr(C, align(4096))]
pub(super) struct EntryTables(UnsafeCell<[u64; 2]>);

const _: () = assert!(size_of::<EntryTables>() == PAGE_SIZE as usize);

// SAFETY: `use_entry_space` vi scrive una volta sola, prima di ogni programma. Poi si legge soltanto.
unsafe impl Sync for EntryTables {}

pub(super) static ENTRY_TABLES: EntryTables = EntryTables(UnsafeCell::new([0; 2]));

/// Posizione, in una radice, del numero che distingue le traduzioni.
const NUMBER: u32 = 48;
const KERNEL_NUMBER: u64 = 1 << NUMBER;
const PROGRAM_NUMBER: u64 = 2 << NUMBER;

/// Almeno un processore è esposto a Meltdown. Un programma può passare dall'uno all'altro.
static SEPARATE_TABLES: AtomicBool = AtomicBool::new(false);

/// Vero se i programmi usano tabelle di pagina senza il kernel. Vale dopo l'avvio di tutti i processori.
#[must_use]
pub fn has_separate_tables() -> bool {
    SEPARATE_TABLES.load(Ordering::Relaxed)
}

/// Pagine di dati che servono a entrare nel kernel.
pub fn entry_pages() -> impl Iterator<Item = (u64, Access)> {
    core::iter::once((ENTRY_TABLES.0.get().addr() as u64, Access::READ))
}

/// Riceve lo spazio che contiene solo ciò che serve a entrare nel kernel. Da qui in poi i programmi usano quello.
///
/// # Safety
///
/// Va chiamata una sola volta, prima di ogni programma, dopo l'avvio di tutti i processori. Lo spazio deve contenere il
/// codice di ingresso e le [`entry_pages`], e non deve essere mai eliminato.
pub unsafe fn use_entry_space(space: &AddressSpace) {
    let kernel = read_register!("ttbr1_el1");
    // SAFETY: nessun programma è ancora partito, quindi nessuno legge questi valori.
    unsafe {
        ENTRY_TABLES
            .0
            .get()
            .write([kernel, space.upper() | PROGRAM_NUMBER]);
    }
}

/// Distingue le traduzioni del kernel da quelle che valgono durante un programma. Il numero sta nella radice della metà
/// superiore, così cambia insieme alle tabelle e in una sola scrittura.
fn number_translations() {
    const NUMBER_IN_UPPER_ROOT: u64 = 1 << 22;
    let upper = read_register!("ttbr1_el1") & ((1 << NUMBER) - 1);
    let control = read_register!("tcr_el1") | NUMBER_IN_UPPER_ROOT;
    // SAFETY: le tabelle restano le stesse. Le traduzioni memorizzate con il numero precedente vengono scartate.
    unsafe {
        asm!(
            "msr ttbr1_el1, {}",
            "msr tcr_el1, {}",
            "isb",
            "tlbi vmalle1",
            "dsb nsh",
            "isb",
            in(reg) upper | KERNEL_NUMBER,
            in(reg) control,
            options(nostack, preserves_flags)
        );
    }
}

fn describe() -> Processor {
    // Procedure `SMCCC_ARCH_WORKAROUND_1` e `SMCCC_ARCH_WORKAROUND_3`.
    let [forget_predictions, forget_history] =
        [firmware::FORGET_PREDICTIONS, firmware::FORGET_HISTORY].map(firmware::procedure);
    let features = read_register!("id_aa64pfr0_el1");
    Processor {
        id: read_register!("midr_el1"),
        separate_predictions: (features >> 56 & 0xf) as u8,
        separate_data: (features >> 60) as u8,
        ignores_history: read_register!("id_aa64mmfr1_el1") >> 60 != 0,
        // `ID_AA64ISAR2_EL1`.
        clears_history: read_register!("s3_0_c0_c6_2") >> 28 & 0xf != 0,
        forget_predictions,
        forget_history,
    }
}

/// Toglie ai programmi ciò che il processore può permettere loro senza che serva: contatori con cui misurare i tempi con
/// precisione, comandi sulle cache e registri di debug. Permette solo i registri vettoriali di base.
fn restrict_programs() {
    /// Lettura dei contatori e comando dei timer, in `CNTKCTL_EL1`.
    const TIMER_ACCESS: u64 = 1 << 9 | 1 << 8 | 0b11;
    /// In `SCTLR_EL1`: comandi sulle cache, lettura della loro descrizione, attesa di interrupt, maschera degli
    /// interrupt, azzeramento a blocchi.
    const COMMANDS: u64 = 1 << 26 | 1 << 16 | 1 << 15 | 1 << 14 | 1 << 9;
    /// In `SCTLR_EL1`: errore se lo stack non è allineato, attesa di eventi permessa.
    const CHECKS: u64 = 1 << 18 | 1 << 4;
    /// In `SCTLR_EL1`: vieta il registro con cui un programma distingue le proprie previsioni, che il kernel non salva.
    const NO_CONTEXT_NUMBER: u64 = 1 << 20;
    /// In `CPACR_EL1`: registri vettoriali e SVE.
    const BASIC_VECTORS: u64 = 0b11 << 20;
    const WIDE_VECTORS: u64 = 0b11 << 24 | 0b11 << 16;
    /// In `MDSCR_EL1`: vieta il canale di debug e spegne tutto il resto.
    const NO_DEBUG_CHANNEL: u64 = 1 << 12;

    let mut control = read_register!("sctlr_el1") & !COMMANDS | CHECKS;
    if read_register!("id_aa64pfr0_el1") >> 56 & 0xf >= 2 {
        control |= NO_CONTEXT_NUMBER;
    }
    let vectors = read_register!("cpacr_el1") & !WIDE_VECTORS | BASIC_VECTORS;
    let timers = read_register!("cntkctl_el1") & !TIMER_ACCESS;
    // SAFETY: i registri esistono in ogni processore e i bit riguardano soltanto i programmi. Il kernel non usa i registri
    // vettoriali.
    unsafe {
        asm!(
            "msr sctlr_el1, {}",
            "msr cpacr_el1, {}",
            "msr cntkctl_el1, {}",
            "msr mdscr_el1, {}",
            in(reg) control,
            in(reg) vectors,
            in(reg) timers,
            in(reg) NO_DEBUG_CHANNEL,
            options(nostack, preserves_flags)
        );
    }
    let has_counters = !matches!(read_register!("id_aa64dfr0_el1") >> 8 & 0xf, 0 | 0xf);
    let has_activity = read_register!("id_aa64pfr0_el1") >> 44 & 0xf != 0;
    // SAFETY: ogni registro si usa solo se il processore dichiara di averlo.
    unsafe {
        if has_counters {
            asm!("msr pmuserenr_el0, xzr", options(nostack, preserves_flags));
        }
        if has_activity {
            // `AMUSERENR_EL0`.
            asm!("msr s3_3_c13_c2_3, xzr", options(nostack, preserves_flags));
        }
        asm!("isb", options(nostack, preserves_flags));
    }
}

/// Attiva le difese sul processore corrente.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati e le tabelle di pagina attive quelle definitive del kernel. Nessun programma
/// deve essere mai stato eseguito da questo processore. Prima serve [`super::set_firmware_calls`].
pub unsafe fn enable_defenses() -> Defenses {
    let defenses = choose(&describe());
    if defenses.separate_tables {
        SEPARATE_TABLES.store(true, Ordering::Relaxed);
    }
    let history = match defenses.history {
        History::Harmless | History::Ignored | History::Exposed => 0,
        History::Loop(count) => u64::from(count),
        History::Instruction => 1 << CLEAR_HISTORY,
        History::Firmware if firmware::is_hypervisor() => 1 << CALL_HYPERVISOR,
        History::Firmware => 1 << CALL_SECURE_MONITOR,
    };
    let tables: *mut ProcessorTables = processors::current();
    // SAFETY: i dati appartengono a questo processore. Li leggono solo l'ingresso dai programmi, che qui non ce ne sono,
    // e `forget_predictions`.
    unsafe {
        (*tables).history = history;
        (*tables).forgets_predictions = defenses.predictions == Predictions::Firmware;
    }
    number_translations();
    restrict_programs();
    defenses
}

/// Impedisce al programma che sta per riprendere su questo processore di influenzare, o di essere influenzato, dalle
/// previsioni lasciate da un altro.
pub fn forget_predictions() {
    // SAFETY: i dati del processore sono validi per sempre e il campo cambia solo in `enable_defenses`.
    if unsafe { (*processors::current()).forgets_predictions } {
        firmware::forget_predictions();
    }
}

/// Su ARM64 non serve: i processori esposti a questo attacco sono altri.
pub fn forget_returns() {}

/// Le difese di ARM64 non dipendono da un registro di controllo.
#[must_use]
pub fn speculation_control() -> Option<(u64, u64)> {
    None
}

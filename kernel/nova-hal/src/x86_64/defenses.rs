//! Difese dagli attacchi basati sull'esecuzione speculativa.
//!
//! Ogni processore dichiara ciò che è e i comandi che offre. [`choose`] ne ricava le difese,
//! [`enable_defenses`] le prepara e il codice di ingresso in `exceptions.rs` le applica a ogni
//! passaggio tra kernel e programmi. Il processore non dichiara di essere vulnerabile, ma al massimo
//! di non esserlo: nel dubbio la difesa resta attiva.
//!
//! I numeri vengono dalla documentazione di Intel e AMD, elencata in
//! `docs/kernel/esecuzione-speculativa.md`.

use core::arch::asm;
use core::arch::x86_64::{__cpuid, __cpuid_count};
use core::sync::atomic::{AtomicU8, Ordering};

use super::registers;
use super::segments::{self, EntryActions};
use super::vectors;
use crate::{BranchDefense, Defenses, HistoryDefense, PredictionBarrier};

pub(super) const SPECULATION_CONTROL: u32 = 0x48;
pub(super) const PREDICTION_COMMAND: u32 = 0x49;
const CAPABILITIES: u32 = 0x10a;
const EXTENDED_FEATURES: u32 = 0xc000_0080;
const AMD_DECODE_CONFIGURATION: u32 = 0xc001_1029;

/// Bit di [`SPECULATION_CONTROL`].
const RESTRICT_BRANCHES: u32 = 1 << 0;
const SEPARATE_SIBLINGS: u32 = 1 << 1;
const IGNORE_HISTORY: u32 = 1 << 10;
/// Bit di [`EXTENDED_FEATURES`].
const AUTOMATIC_RESTRICTION: u64 = 1 << 21;
/// Bit di [`AMD_DECODE_CONFIGURATION`].
const ORDERED_FENCE: u64 = 1 << 1;
/// Zenbleed: senza, un programma può leggere registri vettoriali di altri.
const SAFE_VECTORS: u64 = 1 << 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Vendor {
    Intel,
    /// Anche Hygon, che ne usa i progetti.
    Amd,
    Other,
}

/// Ciò che il processore dichiara.
#[derive(Clone, Copy, Debug)]
struct Features {
    vendor: Vendor,
    family: u32,
    model: u32,
    /// CPUID 7, sottofunzione 0: registri EBX ed EDX.
    leaf_7: [u32; 2],
    /// CPUID 7, sottofunzione 2: registro EDX.
    leaf_7_2: u32,
    /// Registro delle vulnerabilità assenti, di Intel. Zero se manca.
    capabilities: u64,
    /// CPUID 8000_0008: registro EBX.
    amd_8: u32,
    /// CPUID 8000_0021: registri EAX ed ECX.
    amd_21: [u32; 2],
    /// Un programma del computer ospite simula o controlla questo processore.
    virtual_machine: bool,
}

fn has(value: u32, bit: u32) -> bool {
    value >> bit & 1 != 0
}

impl Features {
    fn read() -> Self {
        let first = __cpuid(0);
        let vendor = match (first.ebx, first.edx, first.ecx) {
            // "GenuineIntel", "AuthenticAMD" e "HygonGenuine".
            (0x756e_6547, 0x4965_6e69, 0x6c65_746e) => Vendor::Intel,
            (0x6874_7541, 0x6974_6e65, 0x444d_4163) | (0x6f67_7948, 0x6e65_476e, 0x656e_6975) => {
                Vendor::Amd
            }
            _ => Vendor::Other,
        };
        let version = __cpuid(1);
        let (mut leaf_7, mut leaf_7_2) = ([0; 2], 0);
        if first.eax >= 7 {
            let leaf = __cpuid_count(7, 0);
            leaf_7 = [leaf.ebx, leaf.edx];
            if leaf.eax >= 2 {
                leaf_7_2 = __cpuid_count(7, 2).edx;
            }
        }
        let last = __cpuid(0x8000_0000).eax;
        let amd_8 = if last >= 0x8000_0008 {
            __cpuid(0x8000_0008).ebx
        } else {
            0
        };
        let amd_21 = if last >= 0x8000_0021 {
            let leaf = __cpuid(0x8000_0021);
            [leaf.eax, leaf.ecx]
        } else {
            [0; 2]
        };
        let capabilities = if has(leaf_7[1], 29) {
            // SAFETY: il processore dichiara che il registro esiste.
            unsafe { registers::read(CAPABILITIES) }
        } else {
            0
        };
        Self {
            vendor,
            family: family(version.eax),
            model: model(version.eax),
            leaf_7,
            leaf_7_2,
            capabilities,
            amd_8,
            amd_21,
            virtual_machine: has(version.ecx, 31),
        }
    }

    fn capability(&self, bit: u32) -> bool {
        self.capabilities >> bit & 1 != 0
    }
}

/// Famiglia del processore, dal primo registro di CPUID 1.
fn family(version: u32) -> u32 {
    match version >> 8 & 0xf {
        0xf => 0xf + (version >> 20 & 0xff),
        family => family,
    }
}

/// Modello del processore, dallo stesso registro.
fn model(version: u32) -> u32 {
    match version >> 8 & 0xf {
        6 | 0xf => (version >> 16 & 0xf) << 4 | version >> 4 & 0xf,
        _ => version >> 4 & 0xf,
    }
}

/// Indica se un programma può ricavare dati di altri dai registri AVX (Downfall), e nessun aggiornamento del
/// microcodice lo impedisce. Riguarda le letture sparse di AVX2.
fn leaks_wide_vectors(features: &Features) -> bool {
    /// Haswell, Broadwell e i progetti successivi a Rocket Lake. Quelli che non sono qui né si dichiarano al
    /// sicuro si considerano esposti.
    const UNAFFECTED: [u32; 16] = [
        0x3c, 0x3f, 0x45, 0x46, 0x3d, 0x47, 0x4f, 0x56, 0x8f, 0xcf, 0x97, 0x9a, 0xb7, 0xba, 0xbf,
        0xaa,
    ];
    let is_declared = features.capability(25) || features.capability(26);
    features.vendor == Vendor::Intel
        && has(features.leaf_7[0], 5)
        && !is_declared
        && !(features.family == 6 && UNAFFECTED.contains(&features.model))
}

/// AMD Zen 2, esposto a Zenbleed.
fn is_zen_2(features: &Features) -> bool {
    features.vendor == Vendor::Amd
        && features.family == 0x17
        && matches!(features.model, 0x30..=0x4f | 0x60..=0x7f | 0x90..=0xaf)
}

/// Sceglie le difese per un processore.
fn choose(features: &Features) -> Defenses {
    let intel = features.vendor == Vendor::Intel;
    let amd = features.vendor == Vendor::Amd;
    // I processori AMD usano una propria funzione di CPUID, ma le macchine virtuali anche l'altra.
    let restriction = has(features.leaf_7[1], 26) || has(features.amd_8, 14);
    let barrier = has(features.leaf_7[1], 26) || has(features.amd_8, 12);

    let branches = if amd && has(features.amd_21[0], 8) {
        BranchDefense::Automatic
    } else if features.capability(1) || restriction && has(features.amd_8, 16) {
        BranchDefense::Permanent
    } else if restriction {
        BranchDefense::EveryEntry
    } else {
        BranchDefense::Missing
    };

    // Gli attacchi Retbleed (famiglie da 15h a 17h) e SRSO (17h e 19h) usano i ritorni dalle
    // funzioni, che nessun registro protegge.
    let returns_exposed = amd
        && match features.family {
            0x15..=0x18 => true,
            0x19 => !has(features.amd_21[0], 29),
            _ => false,
        };
    let barrier = match (barrier, returns_exposed) {
        (false, _) => PredictionBarrier::Missing,
        (true, false) => PredictionBarrier::ProgramChange,
        (true, true) => PredictionBarrier::EveryEntry,
    };

    let history = if !intel || branches != BranchDefense::Permanent || features.capability(20) {
        HistoryDefense::Unneeded
    } else if has(features.leaf_7_2, 4) {
        HistoryDefense::Hardware
    } else {
        HistoryDefense::Software
    };

    let buffers = if intel {
        let transactions = has(features.leaf_7[0], 11);
        let sampling = !features.capability(5);
        let abort = transactions && !features.capability(8);
        let device_data = !(13..=15).all(|bit| features.capability(bit));
        let registers = features.capability(28);
        // Senza il comando nel processore l'istruzione non cancella nulla, ma non fa danni.
        sampling || abort || device_data || registers
    } else {
        // La famiglia 19h non dichiara il comando nemmeno quando c'è.
        let command = features.family == 0x19 || has(features.amd_21[0], 5);
        let unaffected = has(features.amd_21[1], 1) && has(features.amd_21[1], 2);
        amd && command && !unaffected
    };

    Defenses {
        // Solo i processori AMD e quelli che lo dichiarano sono al sicuro da Meltdown.
        separate_tables: !(amd || features.capability(0)),
        branches,
        barrier,
        separate_siblings: has(features.leaf_7[1], 27) || has(features.amd_8, 15),
        history,
        clear_buffers: buffers,
        wide_vectors: !leaks_wide_vectors(features),
    }
}

/// Valori di [`SPECULATION_CONTROL`] nel kernel e nei programmi.
fn control_values(defenses: &Defenses) -> [u32; 2] {
    let mut common = 0;
    if defenses.separate_siblings {
        common |= SEPARATE_SIBLINGS;
    }
    if defenses.history == HistoryDefense::Hardware {
        common |= IGNORE_HISTORY;
    }
    match defenses.branches {
        BranchDefense::Permanent => [common | RESTRICT_BRANCHES; 2],
        // Il valore va riscritto a ogni ingresso: nei processori meno recenti scrivere lo stesso
        // valore è ciò che scarta le previsioni dei programmi.
        BranchDefense::EveryEntry => [common | RESTRICT_BRANCHES, common],
        BranchDefense::Automatic | BranchDefense::Missing => [common; 2],
    }
}

const UNKNOWN: u8 = 0;
const SHARED: u8 = 1;
const SEPARATE: u8 = 2;
/// Uguale per tutti i processori, perché da qui dipende il contenuto delle tabelle dei processi.
static TABLES: AtomicU8 = AtomicU8::new(UNKNOWN);
/// Il processore ha il comando che scarta le previsioni al cambio di programma.
static BARRIER: AtomicU8 = AtomicU8::new(UNKNOWN);

/// Vero se i programmi usano tabelle di pagina senza il kernel.
#[must_use]
pub fn has_separate_tables() -> bool {
    TABLES.load(Ordering::Relaxed) == SEPARATE
}

/// Riceve lo spazio che contiene solo ciò che serve a entrare nel kernel. Qui non serve: ogni processo ne ripete le voci
/// nelle proprie tabelle.
///
/// # Safety
///
/// Nessuna condizione su x86-64.
pub unsafe fn use_entry_space(_space: &super::AddressSpace) {}

/// Attiva le difese sul processore corrente.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati. Le tabelle di pagina attive devono essere quelle
/// definitive del kernel. Nessun programma deve essere mai stato eseguito da questo processore.
///
/// # Panics
///
/// Se il processore è esposto a Meltdown e il primo non lo era, o non può usare i registri AVX del primo.
pub unsafe fn enable_defenses() -> Defenses {
    let features = Features::read();
    let mut defenses = choose(&features);

    let tables = if defenses.separate_tables {
        SEPARATE
    } else {
        SHARED
    };
    match TABLES.compare_exchange(UNKNOWN, tables, Ordering::Relaxed, Ordering::Relaxed) {
        Ok(_) | Err(SEPARATE) => {}
        Err(_) => assert!(tables == SHARED, "processori esposti ad attacchi diversi"),
    }
    defenses.separate_tables = has_separate_tables();
    if defenses.barrier == PredictionBarrier::ProgramChange {
        BARRIER.store(1, Ordering::Relaxed);
    }

    let [kernel_control, user_control] = control_values(&defenses);
    let has_control = defenses.separate_siblings
        || matches!(
            defenses.branches,
            BranchDefense::Permanent | BranchDefense::EveryEntry
        );
    // SAFETY: ogni registro si usa solo se il processore dichiara di averlo e i bit scritti aggiungono
    // restrizioni. Quello che ordina le attese esiste in tutti i processori AMD dalla famiglia 10h;
    // in una macchina virtuale può mancare, e se ne occupa il computer ospite.
    unsafe {
        if has_control {
            registers::write(SPECULATION_CONTROL, kernel_control.into());
        }
        if defenses.branches == BranchDefense::Automatic {
            let value = registers::read(EXTENDED_FEATURES);
            registers::write(EXTENDED_FEATURES, value | AUTOMATIC_RESTRICTION);
        }
        if features.vendor == Vendor::Amd
            && features.family >= 0x10
            && !features.virtual_machine
            && !has(features.amd_21[0], 2)
        {
            let value = registers::read(AMD_DECODE_CONFIGURATION);
            registers::write(AMD_DECODE_CONFIGURATION, value | ORDERED_FENCE);
        }
        if is_zen_2(&features) && !features.virtual_machine {
            let value = registers::read(AMD_DECODE_CONFIGURATION);
            registers::write(AMD_DECODE_CONFIGURATION, value | SAFE_VECTORS);
        }
        vectors::enable(defenses.wide_vectors);
    }

    let mut actions = EntryActions::NONE;
    if kernel_control != user_control {
        actions |= EntryActions::CONTROL;
    }
    if defenses.barrier == PredictionBarrier::EveryEntry {
        actions |= EntryActions::BARRIER;
    }
    if defenses.history == HistoryDefense::Software {
        actions |= EntryActions::HISTORY;
    }
    if defenses.clear_buffers {
        actions |= EntryActions::BUFFERS;
    }
    // SAFETY: garantito da chi chiama.
    unsafe {
        segments::configure_entry(
            defenses.separate_tables,
            actions,
            [kernel_control, user_control],
        );
    }
    defenses
}

/// Impedisce al programma che sta per riprendere su questo processore di influenzare, o di essere
/// influenzato, dalle previsioni lasciate da un altro.
pub fn forget_predictions() {
    if BARRIER.load(Ordering::Relaxed) != 0 {
        // SAFETY: il processore dichiara il comando, che scarta soltanto previsioni.
        unsafe { registers::write(PREDICTION_COMMAND, 1) };
    }
}

/// Riempie l'elenco dei ritorni previsti con indirizzi innocui. Va chiamata al cambio di thread: chi
/// riprende non deve trovarvi quelli di un altro.
pub fn forget_returns() {
    // SAFETY: ogni chiamata aggiunge un indirizzo allo stack e alla fine lo stack torna al punto
    // iniziale. Il codice dopo ogni chiamata non viene mai eseguito, se non in anticipo.
    unsafe {
        asm!(
            "mov {count:e}, 16",
            "2:",
            "call 4f",
            "3:",
            "lfence",
            "jmp 3b",
            "4:",
            "call 6f",
            "5:",
            "lfence",
            "jmp 5b",
            "6:",
            "dec {count:e}",
            "jnz 2b",
            "add rsp, 256",
            "lfence",
            count = out(reg) _,
        );
    }
}

/// Valore scelto per il registro di controllo di questo processore mentre esegue il kernel, e valore
/// presente. Serve alle prove: `None` se le difese scelte non usano il registro.
#[must_use]
pub fn speculation_control() -> Option<(u64, u64)> {
    let expected = segments::kernel_control();
    if expected == 0 {
        return None;
    }
    // SAFETY: un valore diverso da zero si sceglie solo se il registro esiste.
    Some((expected.into(), unsafe {
        registers::read(SPECULATION_CONTROL)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Features = Features {
        vendor: Vendor::Intel,
        family: 6,
        model: 0x3c,
        leaf_7: [0; 2],
        leaf_7_2: 0,
        capabilities: 0,
        amd_8: 0,
        amd_21: [0; 2],
        virtual_machine: false,
    };
    /// IBRS, STIBP e registro delle vulnerabilità assenti.
    const INTEL_CONTROLS: u32 = 1 << 26 | 1 << 27 | 1 << 29;

    #[test]
    fn unknown_processors_get_every_available_defense() {
        for vendor in [Vendor::Intel, Vendor::Other] {
            let defenses = choose(&Features { vendor, ..NONE });
            assert!(defenses.separate_tables);
            assert_eq!(defenses.branches, BranchDefense::Missing);
            assert_eq!(defenses.barrier, PredictionBarrier::Missing);
            assert_eq!(control_values(&defenses), [0; 2]);
        }
    }

    #[test]
    fn old_intel_is_defended_at_every_entry() {
        // Haswell con il microcodice aggiornato.
        let defenses = choose(&Features {
            leaf_7: [1 << 11, INTEL_CONTROLS & !(1 << 29) | 1 << 10],
            ..NONE
        });
        assert_eq!(
            defenses,
            Defenses {
                separate_tables: true,
                branches: BranchDefense::EveryEntry,
                barrier: PredictionBarrier::ProgramChange,
                separate_siblings: true,
                history: HistoryDefense::Unneeded,
                clear_buffers: true,
                wide_vectors: true,
            }
        );
        assert_eq!(control_values(&defenses), [0b11, 0b10]);
    }

    #[test]
    fn recent_intel_is_defended_once() {
        // Raptor Lake: nessuna vulnerabilità di Meltdown o MDS, ma dati nei registri (RFDS).
        let capabilities = 1 << 0 | 1 << 1 | 1 << 5 | 1 << 8 | 0b111 << 13;
        let recent = Features {
            leaf_7: [0, INTEL_CONTROLS],
            leaf_7_2: 1 << 4,
            capabilities: capabilities | 1 << 28,
            ..NONE
        };
        let defenses = choose(&recent);
        assert_eq!(
            defenses,
            Defenses {
                separate_tables: false,
                branches: BranchDefense::Permanent,
                barrier: PredictionBarrier::ProgramChange,
                separate_siblings: true,
                history: HistoryDefense::Hardware,
                clear_buffers: true,
                wide_vectors: true,
            }
        );
        assert_eq!(control_values(&defenses), [1 << 10 | 0b11; 2]);

        // Senza il comando per la cronologia dei salti serve il codice.
        let defenses = choose(&Features {
            leaf_7_2: 0,
            capabilities,
            ..recent
        });
        assert_eq!(defenses.history, HistoryDefense::Software);
        assert!(!defenses.clear_buffers);
        let defenses = choose(&Features {
            capabilities: capabilities | 1 << 20,
            ..recent
        });
        assert_eq!(defenses.history, HistoryDefense::Unneeded);
    }

    #[test]
    fn each_missing_guarantee_clears_buffers() {
        let safe = Features {
            leaf_7: [1 << 11, INTEL_CONTROLS],
            capabilities: 1 << 5 | 1 << 8 | 0b111 << 13,
            ..NONE
        };
        assert!(!choose(&safe).clear_buffers);
        for bit in [5, 8, 13, 14, 15] {
            let exposed = Features {
                capabilities: safe.capabilities & !(1 << bit),
                ..safe
            };
            assert!(choose(&exposed).clear_buffers, "bit {bit}");
        }
    }

    #[test]
    fn amd_generations_differ() {
        let amd = |family, amd_8, amd_21| {
            choose(&Features {
                vendor: Vendor::Amd,
                family,
                amd_8,
                amd_21,
                ..NONE
            })
        };
        const CONTROLS: u32 = 1 << 12 | 1 << 14 | 1 << 15;
        // Zen 2.
        let defenses = amd(0x17, CONTROLS, [0; 2]);
        assert!(!defenses.separate_tables && !defenses.clear_buffers);
        assert_eq!(defenses.branches, BranchDefense::EveryEntry);
        assert_eq!(defenses.barrier, PredictionBarrier::EveryEntry);
        // Zen 3, che preferisce un'unica impostazione.
        let defenses = amd(0x19, CONTROLS | 1 << 16, [0; 2]);
        assert_eq!(defenses.branches, BranchDefense::Permanent);
        assert_eq!(defenses.barrier, PredictionBarrier::EveryEntry);
        assert_eq!(defenses.history, HistoryDefense::Unneeded);
        assert!(defenses.clear_buffers);
        // Zen 4.
        let defenses = amd(0x19, CONTROLS, [1 << 8, 0]);
        assert_eq!(defenses.branches, BranchDefense::Automatic);
        assert_eq!(control_values(&defenses), [0b10; 2]);
        // Zen 5.
        let defenses = amd(0x1a, CONTROLS, [1 << 8 | 1 << 5 | 1 << 29, 0b110]);
        assert_eq!(defenses.barrier, PredictionBarrier::ProgramChange);
        assert!(!defenses.clear_buffers);
    }

    #[test]
    fn wide_vectors_need_a_guarantee() {
        let allows = |model, capabilities, leaf_7| {
            choose(&Features {
                model,
                capabilities,
                leaf_7: [leaf_7, 0],
                ..NONE
            })
            .wide_vectors
        };
        const GATHER: u32 = 1 << 5;
        // Skylake, poi con il microcodice aggiornato, e un modello mai visto.
        for model in [0x5e, 0xff] {
            assert!(!allows(model, 0, GATHER));
            assert!(allows(model, 1 << 25, GATHER) && allows(model, 1 << 26, GATHER));
        }
        // Raptor Lake e Sandy Bridge, che non ha letture sparse.
        assert!(allows(0xba, 0, GATHER) && allows(0x2a, 0, 0));
        let amd = |model| Features {
            vendor: Vendor::Amd,
            family: 0x17,
            model,
            leaf_7: [GATHER, 0],
            ..NONE
        };
        assert!(choose(&amd(0x71)).wide_vectors);
        // Zen 2 e Zen 1.
        assert!(is_zen_2(&amd(0x71)) && !is_zen_2(&amd(0x08)));
    }

    #[test]
    fn family_combines_both_fields() {
        assert_eq!(family(0x000b_06a2), 6);
        assert_eq!(family(0x0087_0f10), 0x17);
        assert_eq!(family(0x00a2_0f12), 0x19);
        assert_eq!(model(0x000b_06a2), 0xba);
        assert_eq!(model(0x0087_0f10), 0x71);
        assert_eq!(model(0x0000_0f41), 0x04);
    }

    #[test]
    fn forgetting_returns_keeps_the_stack() {
        forget_returns();
    }
}

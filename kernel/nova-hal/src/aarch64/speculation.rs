//! Scelta delle difese dagli attacchi basati sull'esecuzione speculativa, per i processori ARM64.
//!
//! Un processore recente dichiara di non essere esposto. Per gli altri valgono gli elenchi di ARM e dei produttori, gli
//! stessi che usa Linux: chi non vi compare si considera esposto. I riferimenti sono in
//! `docs/kernel/esecuzione-speculativa.md`.
//!
//! Il file contiene solo calcoli, così si prova anche su Linux.

use core::fmt;

/// Risposta del firmware su una delle sue procedure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Procedure {
    /// Il firmware non la conosce: non dice nulla sul processore.
    Unknown,
    /// Va chiamata.
    Needed,
    /// Il processore non ne ha bisogno.
    Unneeded,
}

impl Procedure {
    /// Interpreta la risposta di `SMCCC_ARCH_FEATURES`.
    pub(crate) fn from_answer(answer: Option<i32>) -> Self {
        match answer {
            Some(0) => Self::Needed,
            Some(1) => Self::Unneeded,
            _ => Self::Unknown,
        }
    }
}

/// Ciò che il processore e il firmware dichiarano.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Processor {
    /// Registro `MIDR_EL1`.
    pub(crate) id: u64,
    /// Campo `CSV2`: da 1 le previsioni dei programmi non valgono nel kernel, da 3 nemmeno la cronologia.
    pub(crate) separate_predictions: u8,
    /// Campo `CSV3`: da 1 il processore non è esposto a Meltdown.
    pub(crate) separate_data: u8,
    /// Campo `ECBHB`: entrando nel kernel il processore ignora la cronologia.
    pub(crate) ignores_history: bool,
    /// Ha l'istruzione `CLRBHB`, che cancella la cronologia.
    pub(crate) clears_history: bool,
    /// Procedura che scarta le previsioni.
    pub(crate) forget_predictions: Procedure,
    /// Procedura che cancella la cronologia.
    pub(crate) forget_history: Procedure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Predictions {
    /// Se ne occupa il processore.
    Separate,
    /// Il firmware le scarta al cambio di programma.
    Firmware,
    /// Serve un aggiornamento del firmware.
    Exposed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum History {
    Harmless,
    Ignored,
    /// Con l'istruzione `CLRBHB`, a ogni ingresso.
    Instruction,
    /// Con questo numero di salti innocui, a ogni ingresso.
    Loop(u8),
    /// Con una chiamata al firmware, a ogni ingresso.
    Firmware,
    Exposed,
}

/// Difese scelte per un processore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(target_arch = "aarch64"),
    expect(unreachable_pub, reason = "altrove serve solo ai test")
)]
pub struct Defenses {
    /// I programmi usano tabelle di pagina senza il kernel (Meltdown).
    pub(crate) separate_tables: bool,
    /// Le previsioni dei salti di un programma non valgono altrove (Spectre, variante 2).
    pub(crate) predictions: Predictions,
    /// La cronologia dei salti di un programma non vale nel kernel (Spectre-BHB).
    pub(crate) history: History,
}

impl fmt::Display for Defenses {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "tabelle separate {}, salti {}, cronologia {}",
            if self.separate_tables {
                "attive"
            } else {
                "non necessarie"
            },
            match self.predictions {
                Predictions::Separate => "protetti dal processore",
                Predictions::Firmware => "scartati dal firmware al cambio di programma",
                Predictions::Exposed => "NON PROTETTI",
            },
            match self.history {
                History::Harmless => "innocua",
                History::Ignored => "ignorata",
                History::Instruction | History::Loop(_) => "cancellata",
                History::Firmware => "cancellata dal firmware",
                History::Exposed => "NON PROTETTA",
            }
        )
    }
}

/// Produttore e modello di un processore, come li indica `MIDR_EL1`.
type Model = (u8, u16);

const ARM: u8 = 0x41;
const BROADCOM: u8 = 0x42;
const CAVIUM: u8 = 0x43;
const HISILICON: u8 = 0x48;
const NVIDIA: u8 = 0x4e;
const QUALCOMM: u8 = 0x51;
const AMPERE: u8 = 0xc0;

fn model(id: u64) -> Model {
    ((id >> 24) as u8, (id >> 4 & 0xfff) as u16)
}

/// Processori senza salti previsti in anticipo, o quasi: nessuna variante 2.
fn has_simple_predictions(model: Model) -> bool {
    matches!(
        model,
        // Cortex-A35, A53 e A55; Brahma B53; TSV110; Kryo 2xx, 3xx e 4xx Silver.
        (ARM, 0xd03..=0xd05)
            | (BROADCOM, 0x100)
            | (HISILICON, 0xd01)
            | (QUALCOMM, 0x801 | 0x803 | 0x805)
    )
}

/// Processori al sicuro da Meltdown che non lo dichiarano.
fn has_separate_data(model: Model) -> bool {
    matches!(
        model,
        // Cortex-A35, A53, A55, A57, A72 e A73.
        (ARM, 0xd03..=0xd05 | 0xd07..=0xd09)
            // Brahma B53, Vulcan, ThunderX2, TSV110 e Carmel.
            | (BROADCOM, 0x100 | 0x516)
            | (CAVIUM, 0x0af)
            | (HISILICON, 0xd01)
            | (NVIDIA, 0x004)
            // Kryo 2xx Gold e Silver, 3xx e 4xx Silver.
            | (QUALCOMM, 0x800 | 0x801 | 0x803 | 0x805)
    )
}

/// Processori in cui la cronologia dei salti è innocua.
fn has_harmless_history(model: Model) -> bool {
    matches!(
        model,
        // Cortex-A35, A53, A55, A510 e A520; Brahma B53; Kryo 2xx, 3xx e 4xx Silver.
        (ARM, 0xd03..=0xd05 | 0xd46 | 0xd80)
            | (BROADCOM, 0x100)
            | (QUALCOMM, 0x801 | 0x803 | 0x805)
    )
}

/// Salti che bastano a sostituire tutta la cronologia.
fn history_length(model: Model) -> Option<u8> {
    Some(match model {
        // Cortex-X3 e Neoverse V2.
        (ARM, 0xd4e | 0xd4f) => 132,
        // Cortex-A715, A720 e A720AE.
        (ARM, 0xd4d | 0xd81 | 0xd89) => 38,
        // Cortex-A78, A78AE, A78C, X1, X1C, A710 e X2; Neoverse V1 e N2; TSV110.
        (ARM, 0xd40 | 0xd41 | 0xd42 | 0xd44 | 0xd47 | 0xd48 | 0xd49 | 0xd4b | 0xd4c)
        | (HISILICON, 0xd01) => 32,
        // Cortex-A76, A76AE e A77; Neoverse N1; Kryo 4xx Gold; HIP09.
        (ARM, 0xd0b..=0xd0e) | (QUALCOMM, 0x804) | (HISILICON, 0xd02) => 24,
        // Ampere1.
        (AMPERE, 0xac3) => 11,
        // Cortex-A57 e A72.
        (ARM, 0xd07 | 0xd08) => 8,
        _ => return None,
    })
}

pub(crate) fn choose(processor: &Processor) -> Defenses {
    let model = model(processor.id);
    let predictions = if processor.separate_predictions >= 1 || has_simple_predictions(model) {
        Predictions::Separate
    } else {
        match processor.forget_predictions {
            Procedure::Needed => Predictions::Firmware,
            Procedure::Unneeded => Predictions::Separate,
            Procedure::Unknown => Predictions::Exposed,
        }
    };
    let history = if processor.separate_predictions >= 3 || has_harmless_history(model) {
        History::Harmless
    } else if processor.ignores_history {
        History::Ignored
    } else if processor.clears_history {
        History::Instruction
    } else if let Some(length) = history_length(model) {
        History::Loop(length)
    } else {
        match processor.forget_history {
            Procedure::Needed => History::Firmware,
            Procedure::Unneeded => History::Harmless,
            Procedure::Unknown => History::Exposed,
        }
    };
    Defenses {
        separate_tables: processor.separate_data == 0 && !has_separate_data(model),
        predictions,
        history,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un processore che non dichiara nulla, con un firmware che non risponde.
    fn silent(maker: u8, part: u16) -> Processor {
        Processor {
            id: u64::from(maker) << 24 | 0xf << 16 | u64::from(part) << 4 | 1,
            separate_predictions: 0,
            separate_data: 0,
            ignores_history: false,
            clears_history: false,
            forget_predictions: Procedure::Unknown,
            forget_history: Procedure::Unknown,
        }
    }

    #[test]
    fn unknown_processors_are_exposed() {
        let unknown = silent(0x46, 1);
        let exposed = Defenses {
            separate_tables: true,
            predictions: Predictions::Exposed,
            history: History::Exposed,
        };
        assert_eq!(choose(&unknown), exposed);
        let answering = Processor {
            forget_predictions: Procedure::Needed,
            forget_history: Procedure::Needed,
            ..unknown
        };
        let defenses = choose(&answering);
        assert_eq!(defenses.predictions, Predictions::Firmware);
        assert_eq!(defenses.history, History::Firmware);
        assert!(defenses.separate_tables);
    }

    #[test]
    fn known_processors_follow_the_published_lists() {
        // Cortex-A53: esegue le istruzioni in ordine.
        let simple = choose(&silent(ARM, 0xd03));
        assert_eq!(
            simple,
            Defenses {
                separate_tables: false,
                predictions: Predictions::Separate,
                history: History::Harmless,
            }
        );
        let old = choose(&silent(ARM, 0xd08));
        assert_eq!(
            old,
            Defenses {
                separate_tables: false,
                predictions: Predictions::Exposed,
                history: History::Loop(8),
            }
        );
        // Cortex-A75, l'unico progetto di ARM esposto a Meltdown.
        assert!(choose(&silent(ARM, 0xd0a)).separate_tables);
    }

    #[test]
    fn processor_features_win_over_loops() {
        let recent = Processor {
            separate_predictions: 1,
            separate_data: 1,
            ..silent(ARM, 0xd0b)
        };
        assert_eq!(
            choose(&recent),
            Defenses {
                separate_tables: false,
                predictions: Predictions::Separate,
                history: History::Loop(24),
            }
        );
        let clearing = Processor {
            clears_history: true,
            ..recent
        };
        assert_eq!(choose(&clearing).history, History::Instruction);
        let ignoring = Processor {
            ignores_history: true,
            ..clearing
        };
        assert_eq!(choose(&ignoring).history, History::Ignored);
        let newest = Processor {
            separate_predictions: 3,
            ..recent
        };
        assert_eq!(choose(&newest).history, History::Harmless);
    }

    #[test]
    fn firmware_answers_are_read_as_published() {
        assert_eq!(Procedure::from_answer(Some(0)), Procedure::Needed);
        assert_eq!(Procedure::from_answer(Some(1)), Procedure::Unneeded);
        assert_eq!(Procedure::from_answer(Some(-1)), Procedure::Unknown);
        assert_eq!(Procedure::from_answer(None), Procedure::Unknown);
    }
}

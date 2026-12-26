//! Scenari di prova: che cosa avviare e quale risultato aspettarsi.

use std::num::NonZero;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;

use crate::cli::VmOptions;
use crate::{Error, image, vm};

/// Codici con cui QEMU termina quando il kernel usa `exit_emulator`, in kernel/nova-hal.
const KERNEL_SUCCESS: i32 = 33;
const KERNEL_FAILURE: i32 = 35;

// I messaggi sono scritti da kernel/nova-kernel e boot/nova-uefi-app, che hanno la stessa versione
// del workspace: vanno cambiati insieme.
const KERNEL_STARTED: &str = concat!("NOVA OS ", env!("CARGO_PKG_VERSION"), ": kernel avviato");

const KERNEL_FINISHED: &str = "NOVA OS: prova completata";

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Scenario {
    /// Il kernel lo riceve come parametro `prova=<nome>`.
    pub(crate) name: &'static str,
    pub(crate) description: &'static str,
    pub(crate) program: Program,
    /// Aggiunge una scheda grafica e un modulo di prova.
    pub(crate) optional_data: bool,
    pub(crate) exit_code: i32,
    pub(crate) messages: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Program {
    /// Il kernel, avviato da Limine.
    Kernel,
    /// Il programma UEFI di prova, avviato direttamente dal firmware.
    Uefi,
}

pub(crate) const DEFAULT: Scenario = Scenario {
    name: "avvio",
    description: "il kernel parte con la sola seriale",
    program: Program::Kernel,
    optional_data: false,
    exit_code: KERNEL_SUCCESS,
    messages: &[
        KERNEL_STARTED,
        "Framebuffer: assente",
        "ACPI: revisione",
        "Moduli: 0",
        KERNEL_FINISHED,
    ],
};

/// Errore da cui il kernel non può riprendere: lo segnala e si ferma.
const fn fatal(
    name: &'static str,
    description: &'static str,
    messages: &'static [&'static str],
) -> Scenario {
    Scenario {
        name,
        description,
        program: Program::Kernel,
        optional_data: false,
        exit_code: KERNEL_FAILURE,
        messages,
    }
}

pub(crate) const ALL: &[Scenario] = &[
    DEFAULT,
    Scenario {
        name: "dati",
        description: "il kernel riceve anche framebuffer e modulo",
        program: Program::Kernel,
        optional_data: true,
        exit_code: KERNEL_SUCCESS,
        messages: &[
            KERNEL_STARTED,
            "Framebuffer: 1280x800",
            "ACPI: revisione",
            "Modulo: prova, 27 byte",
            "Moduli: 1",
            KERNEL_FINISHED,
        ],
    },
    Scenario {
        name: "interruzione",
        description: "il kernel riprende dopo un'eccezione",
        program: Program::Kernel,
        optional_data: false,
        exit_code: KERNEL_SUCCESS,
        messages: &[KERNEL_STARTED, "Eccezione: ", "(#BP)", KERNEL_FINISHED],
    },
    fatal(
        "panic",
        "panic del kernel",
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "kernel/nova-kernel/src/tests.rs",
            "panic richiesto dalla prova",
        ],
    ),
    fatal(
        "divisione",
        "divisione per zero",
        &[KERNEL_STARTED, "[PANIC]", "(#DE)", "file del kernel"],
    ),
    fatal(
        "istruzione",
        "istruzione non valida",
        &[KERNEL_STARTED, "[PANIC]", "(#UD)", "file del kernel"],
    ),
    fatal(
        "indirizzo",
        "indirizzo non rappresentabile",
        &[KERNEL_STARTED, "[PANIC]", "(#GP)", "file del kernel"],
    ),
    fatal(
        "pagina",
        "lettura di memoria non mappata",
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "(#PF), lettura all'indirizzo 0x1000, pagina assente",
            "file del kernel",
        ],
    ),
    fatal(
        "scrittura",
        "scrittura nel codice del kernel",
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "(#PF), scrittura all'indirizzo 0xffffffff",
            "accesso vietato",
        ],
    ),
    fatal(
        "esecuzione",
        "esecuzione di dati",
        &[
            KERNEL_STARTED,
            "[PANIC]",
            "(#PF), esecuzione all'indirizzo 0xffffffff",
            "accesso vietato",
        ],
    ),
    fatal(
        "stack",
        "esaurimento dello stack",
        &[KERNEL_STARTED, "[PANIC]", "(#DF)", "file del kernel"],
    ),
    Scenario {
        name: "uefi",
        description: "programma UEFI di prova, senza kernel",
        program: Program::Uefi,
        optional_data: false,
        // Il programma spegne la macchina tramite il firmware.
        exit_code: 0,
        messages: &[
            concat!("NOVA OS ", env!("CARGO_PKG_VERSION")),
            "NOVA OS: prova di avvio completata",
        ],
    },
];

pub(crate) fn find(name: &str) -> Option<&'static Scenario> {
    ALL.iter().find(|scenario| scenario.name == name)
}

/// Esegue gli scenari in parallelo, uno per processore. Un fallimento non ferma gli altri.
pub(crate) fn run_all(options: &VmOptions) -> Result<(), Error> {
    let builder = image::Builder::prepare(&[Program::Kernel, Program::Uefi])?;
    let run = |scenario: &Scenario| -> Result<String, Error> {
        vm::boot(options, scenario, &builder.create(scenario)?)
    };

    let next = AtomicUsize::new(0);
    let failed = Mutex::new(Vec::new());
    let workers = thread::available_parallelism().map_or(1, NonZero::get);
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(scenario) = ALL.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match run(scenario) {
                        Ok(message) => println!("{message}"),
                        Err(error) => {
                            eprintln!("Scenario {}: {error}", scenario.name);
                            failed
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .push(scenario.name);
                        }
                    }
                }
            });
        }
    });

    let failed = failed.into_inner().unwrap_or_else(PoisonError::into_inner);
    if !failed.is_empty() {
        return Err(format!("scenari non riusciti: {}", failed.join(", ")).into());
    }
    println!("Tutti i {} scenari sono riusciti.", ALL.len());
    Ok(())
}

//! Scenari di prova: che cosa avviare e quale risultato aspettarsi.

use std::path::PathBuf;
use std::thread;

use crate::cli::VmOptions;
use crate::{Error, image, vm};

/// Codici con cui QEMU termina quando il kernel usa `exit_emulator`, in kernel/nova-hal.
const KERNEL_SUCCESS: i32 = 33;
const KERNEL_FAILURE: i32 = 35;

// I messaggi sono scritti da kernel/nova-kernel e boot/nova-uefi-app, che hanno la stessa versione
// del workspace: vanno cambiati insieme.
const KERNEL_STARTED: &str = concat!("NOVA OS ", env!("CARGO_PKG_VERSION"), ": kernel avviato");

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Scenario {
    pub(crate) name: &'static str,
    pub(crate) program: Program,
    pub(crate) exit_code: i32,
    pub(crate) messages: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Program {
    /// Il kernel, avviato da Limine con questi parametri.
    Kernel { command_line: &'static str },
    /// Il programma UEFI di prova, avviato direttamente dal firmware.
    Uefi,
}

pub(crate) const DEFAULT: Scenario = Scenario {
    name: "avvio",
    program: Program::Kernel {
        command_line: "prova=avvio",
    },
    exit_code: KERNEL_SUCCESS,
    messages: &[KERNEL_STARTED, "NOVA OS: prova completata"],
};

pub(crate) const ALL: &[Scenario] = &[
    DEFAULT,
    Scenario {
        name: "panic",
        program: Program::Kernel {
            command_line: "prova=panic",
        },
        exit_code: KERNEL_FAILURE,
        messages: &[
            KERNEL_STARTED,
            "[PANIC]",
            "kernel/nova-kernel/src/main.rs",
            "panic richiesto dalla prova",
        ],
    },
    Scenario {
        name: "uefi",
        program: Program::Uefi,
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

/// Crea le immagini una dopo l'altra e le avvia tutte insieme. Un fallimento non ferma gli altri.
pub(crate) fn run_all(options: &VmOptions) -> Result<(), Error> {
    let images: Vec<(&Scenario, PathBuf)> = ALL
        .iter()
        .map(|scenario| Ok((scenario, image::create(scenario)?)))
        .collect::<Result<_, Error>>()?;

    let failed = thread::scope(|scope| {
        let runs: Vec<_> = images
            .iter()
            .map(|(scenario, image)| {
                let run =
                    move || vm::boot(options, scenario, image).map_err(|error| error.to_string());
                (scenario.name, scope.spawn(run))
            })
            .collect();
        let mut failed = Vec::new();
        for (name, run) in runs {
            match run.join() {
                Ok(Ok(message)) => println!("{message}"),
                Ok(Err(error)) => {
                    eprintln!("Scenario {name}: {error}");
                    failed.push(name);
                }
                Err(_) => {
                    eprintln!("Scenario {name}: errore interno dello strumento");
                    failed.push(name);
                }
            }
        }
        failed
    });
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("scenari non riusciti: {}", failed.join(", ")).into())
    }
}

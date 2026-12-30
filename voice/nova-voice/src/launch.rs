//! Avvio della voce naturale.

use std::fs;
use std::io;
use std::num::NonZero;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Arc;

use nova_rt::ipc::{Event, Handle};

use nova_voice::natural::{Limits, Natural};

/// Cartella del programma e dei suoi dati, dentro quella di questo servizio. Il supporto di installazione non l'ha.
const FOLDER: &str = "giovanni";
const PROGRAM: &str = "programma";
/// Facoltativo: [`Limits::parse`].
const LIMITS: &str = "limiti.txt";
/// Dove il programma vede la propria cartella.
const DATA: &str = "/voce";
/// Memoria del programma. Le pagine facoltative di `servizio.txt` ne contano altrettanta.
const MEMORY: u64 = 352 << 20;
/// Thread che preparano la voce. Con di più non diventa molto più veloce.
const THREADS: &str = "2";
/// Quelli sopra, quello che riceve le frasi e quelli di riserva delle librerie.
const MAX_THREADS: NonZero<u32> = NonZero::new(6).unwrap();

pub(crate) struct Launched {
    pub(crate) natural: Natural<ChildStdin>,
    pub(crate) limits: Limits,
    /// Segnalato a ogni novità.
    event: Arc<Event>,
}

impl Launched {
    pub(crate) fn handle(&self) -> &Handle {
        &self.event.0
    }
}

/// Avvia il programma, se c'è e se il processore può eseguirlo.
pub(crate) fn launch(data: &Path) -> Option<Launched> {
    let folder = data.join(FOLDER);
    let program = folder.join(PROGRAM);
    if !program.exists() {
        return None;
    }
    if !has_instructions() {
        let _ =
            nova_rt::log("Voce naturale non usata: il processore non ha le istruzioni necessarie");
        return None;
    }
    let limits = fs::read_to_string(folder.join(LIMITS)).unwrap_or_default();
    let open = move || {
        let mut child = Command::new(program)
            .args([DATA, THREADS])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .folder(DATA, folder, false)
            .max_threads(MAX_THREADS)
            .max_memory(MEMORY)
            .spawn()
            .inspect_err(|error| {
                let _ = nova_rt::log_format(format_args!("Voce naturale non avviata: {error}"));
            })?;
        let ends = child.stdin.take().zip(child.stdout.take());
        ends.ok_or(io::ErrorKind::BrokenPipe.into())
    };
    let event = Arc::new(Event::new().ok()?);
    let waker = Arc::clone(&event);
    // Se il segnale non parte, la frase si dice comunque con l'altra voce.
    let wake = move || {
        let _ = waker.signal();
    };
    Some(Launched {
        natural: Natural::start(open, wake).ok()?,
        limits: Limits::parse(&limits),
        event,
    })
}

/// Quelle con cui `tools/nova-dev/src/std_library.rs` compila il programma, che esiste solo per x86-64.
#[cfg(target_arch = "x86_64")]
fn has_instructions() -> bool {
    is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("bmi1")
        && is_x86_feature_detected!("bmi2")
        && is_x86_feature_detected!("f16c")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("lzcnt")
        && is_x86_feature_detected!("movbe")
}

#[cfg(not(target_arch = "x86_64"))]
fn has_instructions() -> bool {
    false
}

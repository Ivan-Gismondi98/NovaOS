//! Comandi di base per i file, da usare nella shell di NOVA OS.
//!
//! Accettano le opzioni più usate di quelli di GNU, con gli stessi risultati. Un'opzione che manca è un errore: ignorarla
//! farebbe credere che abbia avuto effetto. Una copia ha il proprio nome solo quando è completa.

#![forbid(unsafe_code)]

mod arguments;
mod copy;
mod ends;
mod folders;
mod list;
mod remove;
mod text;
mod time;

use std::ffi::OsString;
use std::fmt::Display;
use std::io::{self, BufWriter, ErrorKind, Write};
use std::path::Path;
use std::process::ExitCode;

pub use copy::{cp, mv};
pub use ends::{head, tail};
pub use folders::{mkdir, rmdir, touch};
pub use list::ls;
pub use remove::rm;
pub use text::{cat, sort, wc};
pub use time::{date, sleep};

/// Codice di un uso errato.
const MISUSE: u8 = 2;

/// Ciò che ferma subito un comando.
#[derive(Debug)]
pub enum Failure {
    /// Uso errato, con la spiegazione.
    Usage(String),
    /// Chi legge l'uscita non c'è più, come in `cat file | head`, oppure non si può scrivere.
    Output(io::Error),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Output(error)
    }
}

pub type Outcome = Result<(), Failure>;

/// Un comando in esecuzione: dove scrive, e se qualcosa non è riuscito.
pub struct Context {
    name: &'static str,
    output: BufWriter<io::Stdout>,
    has_failed: bool,
}

impl Context {
    /// Riferisce un problema e va avanti con il resto.
    fn report(&mut self, text: impl Display) {
        // Prima ciò che è già stato scritto, così i messaggi restano in ordine.
        let _ = self.output.flush();
        eprintln!("{}: {text}", self.name);
        self.has_failed = true;
    }

    fn report_file(&mut self, path: impl AsRef<Path>, error: &io::Error) {
        self.report(format_args!(
            "{}: {}",
            path.as_ref().display(),
            describe(error)
        ));
    }

    /// Chiede una conferma. Senza una risposta non si fa nulla.
    fn confirm(&mut self, question: impl Display) -> bool {
        let _ = self.output.flush();
        eprint!("{}: {question} [s/N] ", self.name);
        let mut answer = String::new();
        let is_read = io::stdin().read_line(&mut answer).is_ok();
        let answer = answer.trim().to_lowercase();
        is_read && ["s", "sì", "si", "y", "yes"].contains(&&*answer)
    }
}

/// Esegue un comando con gli argomenti del programma.
pub fn run(name: &'static str, command: fn(&mut Context, Vec<OsString>) -> Outcome) -> ExitCode {
    let mut context = Context {
        name,
        output: BufWriter::new(io::stdout()),
        has_failed: false,
    };
    let result = command(&mut context, std::env::args_os().skip(1).collect());
    let result = result.and_then(|()| Ok(context.output.flush()?));
    match result {
        Ok(()) if !context.has_failed => ExitCode::SUCCESS,
        Ok(()) => ExitCode::FAILURE,
        Err(Failure::Usage(text)) => {
            eprintln!("{name}: {text}");
            MISUSE.into()
        }
        // Chi leggeva ha già tutto ciò che voleva.
        Err(Failure::Output(error)) if error.kind() == ErrorKind::BrokenPipe => ExitCode::FAILURE,
        Err(Failure::Output(error)) => {
            eprintln!("{name}: {}", describe(&error));
            ExitCode::FAILURE
        }
    }
}

fn describe(error: &io::Error) -> String {
    let text = match error.kind() {
        ErrorKind::NotFound => "non esiste",
        ErrorKind::PermissionDenied => "permesso negato",
        ErrorKind::ReadOnlyFilesystem => "si può solo leggere",
        ErrorKind::AlreadyExists => "esiste già",
        ErrorKind::IsADirectory => "è una cartella",
        ErrorKind::NotADirectory => "non è una cartella",
        ErrorKind::DirectoryNotEmpty => "la cartella non è vuota",
        ErrorKind::StorageFull => "lo spazio è finito",
        ErrorKind::QuotaExceeded => "lo spazio concesso è finito",
        ErrorKind::InvalidInput | ErrorKind::InvalidFilename => "nome non valido",
        ErrorKind::BrokenPipe => "chi legge non c'è più",
        _ => return error.to_string(),
    };
    text.into()
}

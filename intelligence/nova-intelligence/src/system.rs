//! Modelli, scelte e programma del modello su NOVA OS.

use std::fs;
use std::io;
use std::num::NonZero;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use nova_intelligence_protocol::engine::{Question, Reply};
use nova_intelligence_protocol::{Failure, Model};
use nova_launcher::{Application, INSTALLED};

use crate::{Choice, Engine, News, System};

/// Dove il servizio vede la cartella in cui conserva le scelte.
pub(crate) const FOLDER: &str = "/stato";
/// Cartella del servizio e del programma che esegue il modello.
pub(crate) const ENGINE_FOLDER: &str = "/programmi/intelligenza";
const ENGINE: &str = "/programmi/intelligenza/modello";
const CHOICE: &str = "/stato/scelta.txt";
const NEW_CHOICE: &str = "/stato/scelta.nuova";
/// Dove quel programma vede il modello.
const DATA: &str = "/modello";
/// Oltre ai pesi e alla loro copia riordinata per il calcolo, che è un po' più grande. Basta alla domanda più lunga.
const MORE_MEMORY: u64 = 768 << 20;
/// Con di più la velocità non cresce: il limite diventa la memoria.
const MAX_WORKERS: u64 = 8;

/// Il computer, con i file che il servizio può vedere.
pub struct Computer;

impl System for Computer {
    type Engine = Program;

    fn models(&mut self) -> Vec<Model> {
        let Ok(entries) = fs::read_dir(INSTALLED) else {
            return Vec::new();
        };
        let names = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok());
        let mut models: Vec<_> = names.filter_map(|name| read_model(&name)).collect();
        models.sort_by(|one, other| one.name.cmp(&other.name));
        models
    }

    fn choice(&mut self) -> Choice {
        Choice::parse(&fs::read_to_string(CHOICE).unwrap_or_default())
    }

    fn keep(&mut self, choice: &Choice) -> io::Result<()> {
        fs::write(NEW_CHOICE, choice.text())?;
        fs::rename(NEW_CHOICE, CHOICE)
    }

    fn start(&mut self, model: &Model) -> Result<Program, Failure> {
        if !has_instructions() {
            return Err(Failure::Processor);
        }
        Program::start(model).map_err(|error| {
            eprintln!("Modello linguistico non avviato: {error}");
            Failure::Interrupted
        })
    }
}

fn read_model(name: &str) -> Option<Model> {
    let (application, package) = Application::model(name).ok()?;
    let mut files = package.files.iter();
    Some(Model {
        name: application.name,
        title: application.manifest.title,
        size: files.find(|file| file.path == nova_package::MODEL)?.length,
    })
}

/// Programma che esegue un modello.
pub struct Program {
    child: Child,
    /// Dimensione del modello.
    size: u64,
    input: ChildStdin,
    replies: Receiver<Reply>,
}

impl Program {
    fn start(model: &Model) -> io::Result<Self> {
        let processors = nova_rt::process::own_usage().map_or(1, |usage| usage.processors);
        let workers = processors.clamp(1, MAX_WORKERS) as u32;
        let memory = model.size / 4 * 9 + MORE_MEMORY;
        // Quelli che calcolano, quello che legge le domande, il principale e alcuni di riserva per le librerie.
        let threads = NonZero::<u32>::MIN.saturating_add(2 * workers + 4);
        let mut child = Command::new(ENGINE)
            .args([DATA, &memory.to_string()])
            .env_clear()
            .env("RAYON_NUM_THREADS", workers.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .folder(DATA, Path::new(INSTALLED).join(&model.name), false)
            .max_threads(threads)
            .max_memory(memory)
            .in_background()
            .spawn()?;
        let ends = child.stdin.take().zip(child.stdout.take());
        let (input, mut output) = ends.ok_or(io::ErrorKind::BrokenPipe)?;
        let (sender, replies) = mpsc::channel();
        thread::spawn(move || {
            // Un messaggio errato vale come la fine del programma.
            while let Ok(Some(reply)) = Reply::read(&mut output) {
                if sender.send(reply).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            size: model.size,
            input,
            replies,
        })
    }
}

impl Engine for Program {
    fn ask(&mut self, question: &Question) -> io::Result<()> {
        question.write(&mut self.input)
    }

    fn news(&mut self) -> Option<News> {
        match self.replies.try_recv() {
            Ok(reply) => Some(News::Reply(reply)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(News::Closed),
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let before = used_memory();
        // Può essere già finito.
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Il modello stava tutto in memoria: se è tornata libera, la differenza è almeno la sua dimensione.
        let returned = before.saturating_sub(used_memory());
        if returned >= self.size {
            println!("Modello linguistico terminato: memoria restituita");
        } else {
            println!("Modello linguistico terminato: {returned} byte restituiti");
        }
    }
}

/// Byte usati dal servizio e dai programmi che ha avviato.
fn used_memory() -> u64 {
    const PAGE: u64 = 4096;
    nova_rt::process::own_usage().map_or(0, |usage| usage.pages * PAGE)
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

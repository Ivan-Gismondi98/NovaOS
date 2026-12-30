//! Modelli, scelte e programma del modello su NOVA OS.

use std::fs;
use std::io;
use std::num::NonZero;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use nova_abi::Usage;
use nova_app_client::{Applications, Error, Reply as ManagerReply, Request};
use nova_intelligence_protocol::engine::{Question, Reply};
use nova_intelligence_protocol::{Failure, Memory, Model, Source};
use nova_launcher::{Application, INSTALLED};
use nova_rt::ipc::Channel;

use crate::measures::{self, Measures};
use crate::{Choice, Engine, News, Passage, Permits, System, documents, memories};

/// Dove il servizio vede la cartella in cui conserva le scelte.
pub(crate) const FOLDER: &str = "/stato";
/// Cartella del servizio e del programma che esegue il modello.
pub(crate) const ENGINE_FOLDER: &str = "/programmi/intelligenza";
const ENGINE: &str = "/programmi/intelligenza/modello";
const CHOICE: &str = "/stato/scelta.txt";
const PERMITS: &str = "/stato/permessi.txt";
const MEMORIES: &str = "/stato/domande.txt";
/// Dove il servizio vede i documenti, in sola lettura.
pub(crate) const DOCUMENTS: &str = "/documenti";
/// Dove quel programma vede il modello.
const DATA: &str = "/modello";
/// Oltre ai pesi e alla loro copia riordinata per il calcolo, che è un po' più grande. Basta alla domanda più lunga.
const MORE_MEMORY: u64 = 512 << 20;
/// Con di più la velocità non cresce: il limite diventa la memoria.
const MAX_WORKERS: u64 = 8;

/// Tra una misura del computer e la successiva, almeno.
const BETWEEN_MEASURES: Duration = Duration::from_secs(5);
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Il computer, con i file che il servizio può vedere.
pub struct Computer {
    /// Il gestore delle applicazioni, da cui si può soltanto misurare. Assente se non risponde.
    applications: Option<Applications>,
    start: Instant,
    /// Le ultime due misure.
    before: Option<Measures>,
    last: Option<Measures>,
}

impl Computer {
    #[must_use]
    pub fn new(applications: Option<Channel>) -> Self {
        Self {
            applications: applications.map(Applications::new),
            start: Instant::now(),
            before: None,
            last: None,
        }
    }

    fn ask(&mut self, request: &Request<'_>) -> Option<ManagerReply> {
        let result = self.applications.as_mut()?.ask(request, TIMEOUT);
        if matches!(result, Err(Error::Call(_) | Error::Protocol)) {
            // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
            self.applications = None;
        }
        result.ok()
    }

    fn usage(&mut self, request: &Request<'_>) -> Option<Usage> {
        match self.ask(request)? {
            ManagerReply::Usage(usage) => Some(usage),
            _ => None,
        }
    }

    fn measure(&mut self) -> Option<Measures> {
        let mut measures = Measures {
            time: self.start.elapsed(),
            machine: self.usage(&Request::GetMachineUsage)?,
            level: match self.ask(&Request::GetMemoryLevel)? {
                ManagerReply::MemoryLevel(level) => level,
                _ => return None,
            },
            programs: Vec::new(),
        };
        for index in 0.. {
            let Some(ManagerReply::Running { id, name }) = self.ask(&Request::GetRunning(index))
            else {
                break;
            };
            // Può essere appena finita.
            if let Some(usage) = self.usage(&Request::GetUsage(id)) {
                let title = Application::available(&name)
                    .map_or(name, |application| application.manifest.title);
                measures.programs.push((id, title, usage));
            }
        }
        Some(measures)
    }
}

/// Un file scritto a metà non prende il posto del precedente.
fn replace(path: &str, text: &str) -> io::Result<()> {
    let new = Path::new(path).with_extension("nuova");
    fs::write(&new, text)?;
    fs::rename(new, path)
}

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
        replace(CHOICE, &choice.text())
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

    fn clock(&mut self) -> u64 {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        now.unwrap_or_default().as_secs()
    }

    fn permits(&mut self) -> Permits {
        Permits::parse(&fs::read_to_string(PERMITS).unwrap_or_default())
    }

    fn keep_permits(&mut self, permits: &Permits) -> io::Result<()> {
        replace(PERMITS, &permits.text())
    }

    fn memories(&mut self) -> Vec<Memory> {
        memories::parse(&fs::read_to_string(MEMORIES).unwrap_or_default())
    }

    fn keep_memories(&mut self, memories: &[Memory]) -> io::Result<()> {
        if !memories.is_empty() {
            return replace(MEMORIES, &memories::text(memories));
        }
        match fs::remove_file(MEMORIES) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        if fs::exists(MEMORIES)? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        println!("Intelligenza artificiale: domande ricordate cancellate");
        Ok(())
    }

    fn watch(&mut self) {
        let last = self.last.as_ref();
        if last.is_some_and(|last| self.start.elapsed() < last.time + BETWEEN_MEASURES) {
            return;
        }
        if let Some(measures) = self.measure() {
            self.before = self.last.replace(measures);
        }
    }

    fn read(&mut self, source: Source, question: &str) -> Option<Passage> {
        let title = source.title();
        match source {
            Source::Computer => {
                let now = self.measure()?;
                // Una misura appena presa non basta a dire quanto lavorano i processori.
                let is_recent = |other: &Measures| now.time < other.time + Duration::from_secs(1);
                let before = self.last.as_ref().filter(|last| !is_recent(last));
                let before = before.or(self.before.as_ref());
                Some(Passage {
                    title: title.into(),
                    text: measures::describe(before, &now),
                })
            }
            Source::Documents => {
                let (name, text) = documents::describe(Path::new(DOCUMENTS), question);
                let title = match name {
                    Some(name) => format!("Documento «{name}»"),
                    None => "Nomi dei documenti".into(),
                };
                Some(Passage { title, text })
            }
            Source::History => None,
        }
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

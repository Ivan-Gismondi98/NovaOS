//! Avvio dei comandi con la sola libreria standard: su NOVA OS non ci sono numeri di file da trasmettere.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
#[cfg(target_os = "nova")]
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use brush_core::ExecutionResult;
use brush_core::extensions::{DefaultTaskSpawner, ProcessLauncher, TaskSpawner};
use brush_core::openfiles::{OpenFile, OpenFiles};
use brush_core::processes::{ChildProcess, LaunchRequest};
use brush_core::tasks::TaskHandle;

#[cfg(target_os = "nova")]
use crate::applications::open as open_application;
#[cfg(target_os = "nova")]
use crate::terminal::{self, Connected, Keyboard, Session};

/// I comandi di NOVA OS. Un programma copiato tra i documenti non si avvia.
const COMMANDS: &str = "/programmi";
/// Percorso di fantasia che distingue un'applicazione da un comando: la shell non ne vede i file.
const APPLICATIONS: &str = "/applicazioni";
/// Codice di un comando interrotto dal sistema, come in bash quando riceve SIGKILL.
const INTERRUPTED: u8 = 128 + 9;
/// Come in bash dopo Ctrl+C.
#[cfg(target_os = "nova")]
const INTERRUPTED_BY_USER: u8 = 128 + 2;
/// Limite per un comando e per quelli che avvia. Non toglie memoria finché non la usano.
#[cfg(target_os = "nova")]
const MEMORY: u64 = 256 << 20;

#[derive(Clone, Default)]
pub(crate) struct Launcher;

tokio::task_local! {
    /// Un comando avviato con `&`: Ctrl+C non lo riguarda.
    static IS_BACKGROUND: bool;
}

fn is_background() -> bool {
    IS_BACKGROUND.try_with(|value| *value).unwrap_or(false)
}

/// Come quello di brush, ma ricorda che cosa è in secondo piano.
#[derive(Clone, Default)]
pub(crate) struct Spawner;

impl TaskSpawner for Spawner {
    fn spawn<F>(&self, future: F) -> TaskHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        DefaultTaskSpawner.spawn(IS_BACKGROUND.scope(true, future))
    }

    fn spawn_blocking<F>(
        &self,
        future: F,
    ) -> impl Future<Output = TaskHandle<F::Output>> + Send + use<F>
    where
        F: Future + Send + 'static,
        F::Output: Send + Sync + 'static,
    {
        DefaultTaskSpawner.spawn_blocking(IS_BACKGROUND.scope(is_background(), future))
    }
}

impl ProcessLauncher for Launcher {
    fn spawn(&self, request: LaunchRequest) -> io::Result<ChildProcess> {
        if let Some(name) = application(&request.program) {
            open_application(name)?;
            if !request.args.is_empty() {
                eprintln!(
                    "{name}: aperta, ma dalla shell non si può ancora indicarle che cosa mostrare"
                );
            }
            return Ok(ChildProcess::from_future(async {
                Ok(ExecutionResult::new(0))
            }));
        }
        let running = Running::start(request)?;
        let end = tokio::task::spawn_blocking(move || running.wait());
        Ok(ChildProcess::from_future(async move {
            let code = end.await.map_err(io::Error::other)??;
            Ok(ExecutionResult::new(code))
        }))
    }

    /// Un programma non può prendere il posto di un altro: la shell ne attende la fine e termina con lo stesso codice.
    fn exec(&self, request: LaunchRequest) -> io::Error {
        match Running::start(request).and_then(Running::wait) {
            Ok(code) => std::process::exit(code.into()),
            Err(error) => error,
        }
    }

    /// Un nome che non è un comando può essere quello di un'applicazione. Se non lo è, lo dirà il gestore.
    fn find(&self, name: &str) -> Option<PathBuf> {
        let is_name = cfg!(target_os = "nova") && !name.is_empty() && !name.contains('/');
        is_name.then(|| Path::new(APPLICATIONS).join(name))
    }

    #[cfg(target_os = "nova")]
    fn is_interrupted(&self) -> bool {
        !is_background() && terminal::session().is_some_and(Session::is_interrupted)
    }
}

/// Un comando e i thread che gli trasmettono ciò che non può ricevere direttamente, come i file.
struct Running {
    child: Child,
    outputs: Vec<JoinHandle<()>>,
    #[cfg(target_os = "nova")]
    keys: Keys,
}

/// Il comando e il terminale, se la shell ne ha uno.
#[cfg(target_os = "nova")]
#[derive(Default)]
struct Keys {
    connected: Option<Arc<Connected>>,
    keyboard: Option<Keyboard>,
    is_background: bool,
}

impl Running {
    /// Il comando riceve solo i tre flussi ordinari, non gli altri file aperti dalla shell.
    fn start(mut request: LaunchRequest) -> io::Result<Self> {
        if cfg!(target_os = "nova") && !is_command(&request.program) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // Ciò che la shell ha già scritto deve comparire prima.
        io::stdout().flush()?;

        let mut command = Command::new(&request.program);
        command
            .args(&request.args)
            .env_clear()
            .envs(request.env)
            .current_dir(&request.working_dir);
        #[cfg(target_os = "nova")]
        std::os::nova::CommandExt::share_memory(&mut command, MEMORY);

        let files = &mut request.open_files;
        let file = files.remove_fd(OpenFiles::STDIN_FD);
        // Per NOVA OS i tasti passano da un flusso, che la shell riempie finché il comando è attivo.
        #[cfg(target_os = "nova")]
        let (file, keys) = match file {
            Some(OpenFile::Stream(stream)) if stream.is_terminal() => {
                let (reader, writer) = io::pipe()?;
                let rest = reader.try_clone()?;
                (Some(reader.into()), Some((rest, writer)))
            }
            file => (file, None),
        };
        let (stream, input) = input(file)?;
        command.stdin(stream);
        let (stream, output) = self::output(files.remove_fd(OpenFiles::STDOUT_FD))?;
        command.stdout(stream);
        let (stream, error) = self::output(files.remove_fd(OpenFiles::STDERR_FD))?;
        command.stderr(stream);

        let mut child = command.spawn()?;
        // Trattiene i flussi del comando: chi legge non ne vedrebbe mai la fine.
        drop(command);
        #[cfg(target_os = "nova")]
        let keys = match terminal::session() {
            Some(session) => {
                let connected = Keys::connect(session, child.id(), keys);
                if connected.is_err() {
                    // Senza terminale non si potrebbe più fermare.
                    let _ = child.kill();
                }
                connected?
            }
            None => Keys::default(),
        };

        if let (Some(from), Some(to)) = (input, child.stdin.take()) {
            // Termina da sé quando il comando smette di leggere.
            thread::spawn(move || copy(from, to));
        }
        let mut outputs = Vec::new();
        if let (Some(from), Some(to)) = (child.stdout.take(), output) {
            outputs.push(thread::spawn(move || copy(from, to)));
        }
        if let (Some(from), Some(to)) = (child.stderr.take(), error) {
            outputs.push(thread::spawn(move || copy(from, to)));
        }
        Ok(Self {
            child,
            outputs,
            #[cfg(target_os = "nova")]
            keys,
        })
    }

    fn wait(mut self) -> io::Result<u8> {
        let status = self.child.wait()?;
        for output in self.outputs {
            output
                .join()
                .map_err(|_| io::Error::other("copia interrotta"))?;
        }
        #[cfg(target_os = "nova")]
        if self.keys.finish() {
            return Ok(INTERRUPTED_BY_USER);
        }
        Ok(status.code().map_or(INTERRUPTED, |code| code as u8))
    }
}

#[cfg(target_os = "nova")]
impl Keys {
    fn connect(
        session: &'static Session,
        process: u32,
        pipe: Option<(io::PipeReader, io::PipeWriter)>,
    ) -> io::Result<Self> {
        let is_background = is_background();
        let connected = Arc::new(session.add(process, is_background)?);
        let start = |pipe| Keyboard::start(session, Arc::clone(&connected), pipe);
        let keyboard = pipe.map(start).transpose()?;
        Ok(Self {
            connected: Some(connected),
            keyboard,
            is_background,
        })
    }

    /// Il comando è finito. Vero se lo ha fermato l'utente: allora la shell abbandona anche il resto della riga.
    fn finish(self) -> bool {
        let Some(session) = terminal::session() else {
            return false;
        };
        if let Some(keyboard) = self.keyboard {
            keyboard.finish(session);
        }
        let connected = self.connected.filter(|_| !self.is_background);
        let is_stopped = connected.is_some_and(|connected| connected.was_stopped());
        if is_stopped {
            session.interrupt();
        }
        is_stopped
    }
}

/// Nome dell'applicazione da aprire, se non è un comando.
fn application(program: &Path) -> Option<&str> {
    let is_one = program.parent() == Some(Path::new(APPLICATIONS));
    program.file_name().filter(|_| is_one)?.to_str()
}

#[cfg(not(target_os = "nova"))]
fn open_application(_name: &str) -> io::Result<()> {
    Err(io::ErrorKind::NotFound.into())
}

fn is_command(program: &Path) -> bool {
    program.parent() == Some(Path::new(COMMANDS))
}

/// Il flusso da dare al comando e, se non si può dare direttamente, il file da copiarvi.
fn input(file: Option<OpenFile>) -> io::Result<(Stdio, Option<OpenFile>)> {
    Ok(match file {
        None => (Stdio::null(), None),
        Some(OpenFile::Stdin(_)) => (Stdio::inherit(), None),
        Some(OpenFile::PipeReader(reader)) => (reader.try_clone()?.into(), None),
        file => (Stdio::piped(), file),
    })
}

/// Come [`input`], per ciò che il comando scrive.
fn output(file: Option<OpenFile>) -> io::Result<(Stdio, Option<OpenFile>)> {
    Ok(match file {
        None => (Stdio::null(), None),
        Some(OpenFile::Stdout(_)) => (io::stdout().into(), None),
        Some(OpenFile::Stderr(_)) => (io::stderr().into(), None),
        Some(OpenFile::PipeWriter(writer)) => (writer.try_clone()?.into(), None),
        file => (Stdio::piped(), file),
    })
}

fn copy(mut from: impl Read, mut to: impl Write) {
    // Un errore indica che l'altro capo è chiuso: non resta nulla da copiare.
    let _ = io::copy(&mut from, &mut to);
    let _ = to.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_names_can_be_applications() {
        let name = |path| application(Path::new(path));
        assert_eq!(name("/applicazioni/wordcraft"), Some("wordcraft"));
        for path in [
            "/programmi/ls",
            "/applicazioni",
            "/applicazioni/a/b",
            "wordcraft",
        ] {
            assert_eq!(name(path), None, "{path}");
        }
    }

    #[test]
    fn only_system_commands_are_started() {
        assert!(is_command(Path::new("/programmi/hexyl")));
        for program in [
            "/documenti/hexyl",
            "/programmi/../documenti/hexyl",
            "/programmi/applicazioni/hexyl",
            "programmi/hexyl",
            "hexyl",
            "/programmi",
        ] {
            assert!(!is_command(Path::new(program)), "{program}");
        }
    }
}

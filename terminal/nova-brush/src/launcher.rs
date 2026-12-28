//! Avvio dei comandi con la sola libreria standard: su NOVA OS non ci sono numeri di file da trasmettere.

use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};

use brush_core::ExecutionResult;
use brush_core::extensions::ProcessLauncher;
use brush_core::openfiles::{OpenFile, OpenFiles};
use brush_core::processes::{ChildProcess, LaunchRequest};

/// I comandi di NOVA OS. Un programma copiato tra i documenti non si avvia.
const COMMANDS: &str = "/programmi";
/// Codice di un comando interrotto dal sistema, come in bash quando riceve SIGKILL.
const INTERRUPTED: u8 = 128 + 9;
/// Limite per un comando e per quelli che avvia. Non toglie memoria finché non la usano.
#[cfg(target_os = "nova")]
const MEMORY: u64 = 256 << 20;

#[derive(Clone, Default)]
pub(crate) struct Launcher;

impl ProcessLauncher for Launcher {
    fn spawn(&self, request: LaunchRequest) -> io::Result<ChildProcess> {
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
}

/// Un comando e i thread che gli trasmettono ciò che non può ricevere direttamente, come i file.
struct Running {
    child: Child,
    outputs: Vec<JoinHandle<()>>,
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
        let (stream, input) = input(files.remove_fd(OpenFiles::STDIN_FD))?;
        command.stdin(stream);
        let (stream, output) = self::output(files.remove_fd(OpenFiles::STDOUT_FD))?;
        command.stdout(stream);
        let (stream, error) = self::output(files.remove_fd(OpenFiles::STDERR_FD))?;
        command.stderr(stream);

        let mut child = command.spawn()?;
        // Trattiene i flussi del comando: chi legge non ne vedrebbe mai la fine.
        drop(command);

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
        Ok(Self { child, outputs })
    }

    fn wait(mut self) -> io::Result<u8> {
        let status = self.child.wait()?;
        for output in self.outputs {
            output
                .join()
                .map_err(|_| io::Error::other("copia interrotta"))?;
        }
        Ok(status.code().map_or(INTERRUPTED, |code| code as u8))
    }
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

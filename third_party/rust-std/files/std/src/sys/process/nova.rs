//! Avvio di altri programmi.
//!
//! Il nuovo processo riceve argomenti, variabili, cartelle e flussi con il protocollo di
//! `nova_program::startup`. Le cartelle sono quelle di questo programma, con gli stessi diritti, oppure
//! quelle indicate con `std::os::nova::CommandExt`.

use nova_program::files::{self, Access};
use nova_program::startup::{self, Kind};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::pipe::{self, Reader, Writer};
use nova_rt::process::{self, Launch, Limits, Outcome, Priority, Program};

use super::env::{CommandEnv, CommandEnvs, CommandResolvedEnvs};
pub use crate::ffi::OsString as EnvKey;
use crate::ffi::{OsStr, OsString};
use crate::num::NonZero;
use crate::path::{Path, PathBuf};
use crate::process::StdioPipes;
use crate::sys::fs::{File, normalize, share as fs_share};
use crate::sys::pal::{Folder, call_error, environment, file_error};
use crate::sys::pipe::Pipe;
use crate::sys::unsupported;
use crate::time::Duration;
use crate::{env, fmt, fs, io, mem};

/// Pagine concesse a ogni programma avviato, sottratte a questo finché non termina.
const PAGES: u64 = 2048;
const PAGE_SIZE: u64 = 4096;
/// Attesa massima perché il nuovo programma legga ognuno dei propri dati di avvio.
const TIMEOUT: Duration = Duration::from_secs(30);

////////////////////////////////////////////////////////////////////////////////
// Command
////////////////////////////////////////////////////////////////////////////////

pub struct Command {
    program: OsString,
    args: Vec<OsString>,
    env: CommandEnv,

    cwd: Option<OsString>,
    stdin: Option<Stdio>,
    stdout: Option<Stdio>,
    stderr: Option<Stdio>,
    /// Cartelle concesse al posto di quelle di questo programma.
    folders: Option<Vec<GrantedFolder>>,
    services: Vec<(OsString, Handle)>,
    signals: Vec<Handle>,
    limits: Limits,
    pages: u64,
    /// `pages` è solo un limite, vedere [`Launch::share_pages`].
    share_pages: bool,
    many_threads: bool,
    can_place: bool,
}

struct GrantedFolder {
    /// Percorso in cui il nuovo programma la vede.
    path: PathBuf,
    /// Percorso in questo programma.
    source: PathBuf,
    is_writable: bool,
}

#[derive(Debug)]
pub enum Stdio {
    Inherit,
    Null,
    MakePipe,
    ParentStdout,
    ParentStderr,
    Pipe(Pipe),
    #[allow(dead_code)] // This variant exists only for the Debug impl
    InheritFile(File),
}

impl Command {
    pub fn new(program: &OsStr) -> Command {
        Command {
            program: program.to_owned(),
            args: vec![program.to_owned()],
            env: Default::default(),
            cwd: None,
            stdin: None,
            stdout: None,
            stderr: None,
            folders: None,
            services: Vec::new(),
            signals: Vec::new(),
            limits: Limits::NONE,
            pages: PAGES,
            share_pages: false,
            many_threads: false,
            can_place: false,
        }
    }

    pub fn folder(&mut self, path: &Path, source: &Path, is_writable: bool) {
        self.folders.get_or_insert_default().push(GrantedFolder {
            path: normalize(Path::new("/"), path),
            source: source.to_owned(),
            is_writable,
        });
    }

    pub fn no_folders(&mut self) {
        self.folders.get_or_insert_default();
    }

    pub fn service(&mut self, name: &str, handle: u64) {
        self.services.extend(Handle::from_raw(handle).map(|handle| (name.into(), handle)));
    }

    pub fn signals(&mut self, handles: impl IntoIterator<Item = u64>) {
        self.signals.extend(handles.into_iter().filter_map(Handle::from_raw));
    }

    pub fn writes_to(&mut self, handle: u64) -> io::Result<()> {
        if let Some(handle) = Handle::from_raw(handle) {
            let writer = Writer(handle);
            let error = writer.try_clone().map_err(call_error)?;
            self.stdout = Some(Stdio::Pipe(Pipe::Writer(writer)));
            self.stderr = Some(Stdio::Pipe(Pipe::Writer(error)));
        }
        Ok(())
    }

    pub fn max_threads(&mut self, count: u32) {
        self.limits.threads = count;
        self.many_threads = false;
    }

    pub fn many_threads(&mut self, count: u32) {
        self.max_threads(count);
        self.many_threads = true;
    }

    pub fn max_memory(&mut self, bytes: u64) {
        self.pages = (bytes / PAGE_SIZE).max(PAGES);
        self.share_pages = false;
    }

    pub fn share_memory(&mut self, bytes: u64) {
        self.max_memory(bytes);
        self.share_pages = true;
    }

    pub fn in_background(&mut self) {
        self.limits.priority = Priority::Background;
    }

    pub fn can_place(&mut self) {
        self.can_place = true;
    }

    pub fn arg(&mut self, arg: &OsStr) {
        self.args.push(arg.to_owned());
    }

    pub fn env_mut(&mut self) -> &mut CommandEnv {
        &mut self.env
    }

    pub fn cwd(&mut self, dir: &OsStr) {
        self.cwd = Some(dir.to_owned());
    }

    pub fn stdin(&mut self, stdin: Stdio) {
        self.stdin = Some(stdin);
    }

    pub fn stdout(&mut self, stdout: Stdio) {
        self.stdout = Some(stdout);
    }

    pub fn stderr(&mut self, stderr: Stdio) {
        self.stderr = Some(stderr);
    }

    pub fn get_program(&self) -> &OsStr {
        &self.program
    }

    pub fn get_args(&self) -> CommandArgs<'_> {
        let mut iter = self.args.iter();
        iter.next();
        CommandArgs { iter }
    }

    pub fn get_envs(&self) -> CommandEnvs<'_> {
        self.env.iter()
    }

    pub fn get_env_clear(&self) -> bool {
        self.env.does_clear()
    }

    pub fn get_resolved_envs(&self) -> CommandResolvedEnvs {
        CommandResolvedEnvs::new(self.env.capture())
    }

    pub fn get_current_dir(&self) -> Option<&Path> {
        self.cwd.as_ref().map(|cs| Path::new(cs))
    }

    pub fn spawn(
        &mut self,
        default: Stdio,
        needs_stdin: bool,
    ) -> io::Result<(Process, StdioPipes)> {
        let null = Stdio::Null;
        let default_input = if needs_stdin { &default } else { &null };
        let environment = environment();
        let services = mem::take(&mut self.services);
        let signals = mem::take(&mut self.signals);

        let program = Program::from_file(&self.read_program()?).map_err(call_error)?;
        let directory = match &self.cwd {
            Some(directory) => fs::canonicalize(directory)?,
            // Quella di questo programma potrebbe non esistere per il nuovo.
            None if self.folders.is_some() => PathBuf::from("/"),
            None => env::current_dir()?,
        };
        let variables = self.env.capture();
        for name in variables.keys() {
            crate::sys::env::check(name)?;
        }
        let input = self.stdin.as_ref().unwrap_or(default_input);
        let (input, stdin) = input.reader(&environment.input)?;
        let output = self.stdout.as_ref().unwrap_or(&default);
        let (output, stdout) = output.writer(&environment.output)?;
        let error = self.stderr.as_ref().unwrap_or(&default);
        let (error, stderr) = error.writer(&environment.error)?;

        let folders: Vec<(PathBuf, Handle)> = match &self.folders {
            Some(folders) => folders
                .iter()
                .map(|folder| {
                    let access = if folder.is_writable { Access::ALL } else { Access::READ };
                    Ok((folder.path.clone(), fs_share(&folder.source, access)?))
                })
                .collect::<io::Result<_>>()?,
            None => environment
                .folders
                .read()
                .unwrap()
                .iter()
                .map(|folder| Ok((folder.path.clone(), share(folder)?)))
                .collect::<io::Result<_>>()?,
        };

        let mut launch = Launch {
            pages: self.pages,
            share_pages: self.share_pages,
            many_threads: self.many_threads,
            stack_pages: startup::STACK_PAGES,
            limits: self.limits,
            can_place: self.can_place,
            ..Launch::ORDINARY
        };
        let (channel, process) = loop {
            // Anche un avvio fallito può aver già consegnato il canale.
            let [channel, other] = Channel::pair().map_err(call_error)?;
            match program.start_with(&launch, Some(other.0)) {
                Err(CallError::Memory) if launch.pages > PAGES && !launch.share_pages => {
                    launch.pages = (launch.pages / 2).max(PAGES);
                }
                result => break (channel, result.map_err(call_error)?),
            }
        };
        let process = Process(process);
        let send = |kind, data: &OsStr, handle| {
            startup::send(&channel, kind, data.as_encoded_bytes(), handle, Some(TIMEOUT))
        };
        let result: io::Result<()> = try {
            for argument in &self.args {
                accept(send(Kind::Argument, argument, None))?;
            }
            for (name, value) in &variables {
                let mut variable = name.clone();
                variable.push("=");
                variable.push(value);
                accept(send(Kind::Variable, &variable, None))?;
            }
            for (path, handle) in folders {
                accept(send(Kind::Folder, path.as_os_str(), Some(handle)))?;
            }
            for handle in signals {
                accept(send(Kind::Signals, OsStr::new(""), Some(handle)))?;
            }
            for (name, handle) in services {
                accept(send(Kind::Service, &name, Some(handle)))?;
            }
            accept(send(Kind::Directory, directory.as_os_str(), None))?;
            for (kind, handle) in
                [(Kind::Input, input), (Kind::Output, output), (Kind::Error, error)]
            {
                if handle.is_some() {
                    accept(send(kind, OsStr::new(""), handle))?;
                }
            }
            accept(send(Kind::End, OsStr::new(""), None))?;
        };
        if let Err(error) = result {
            let _ = process.0.stop();
            return Err(error);
        }
        Ok((process, StdioPipes { stdin, stdout, stderr }))
    }

    /// Un nome senza `/` si cerca nelle cartelle della variabile `PATH` del nuovo programma.
    fn read_program(&self) -> io::Result<Vec<u8>> {
        if self.program.as_encoded_bytes().contains(&b'/') {
            return fs::read(&self.program);
        }
        let folders = self.env.capture().remove(OsStr::new("PATH")).unwrap_or_default();
        for folder in env::split_paths(&folders) {
            let path: PathBuf = folder.join(&self.program);
            match fs::read(path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                result => return result,
            }
        }
        Err(io::ErrorKind::NotFound.into())
    }
}

/// Un programma può terminare senza leggere i dati di avvio: non è un errore.
fn accept(result: Result<(), CallError>) -> io::Result<()> {
    match result {
        Err(CallError::Closed) => Ok(()),
        result => result.map_err(call_error),
    }
}

/// Nuovo canale per la stessa cartella, con tutti i diritti di questo programma.
fn share(folder: &Folder) -> io::Result<Handle> {
    let mut files = folder.files.lock().unwrap();
    let write = Access { read: false, write: true };
    let mut result = files.share(Access::ALL, b"");
    for access in [Access::READ, write] {
        if result.as_ref().err() != Some(&files::Error::Refused(files::Refusal::Denied)) {
            break;
        }
        result = files.share(access, b"");
    }
    result.map(|channel| channel.0).map_err(file_error)
}

fn clone_reader(reader: &Reader) -> io::Result<Handle> {
    reader.try_clone().map(|reader| reader.0).map_err(call_error)
}

fn clone_writer(writer: &Writer) -> io::Result<Handle> {
    writer.try_clone().map(|writer| writer.0).map_err(call_error)
}

impl Stdio {
    /// Handle da consegnare al nuovo programma e capo che resta a questo.
    fn reader(&self, own: &Option<Reader>) -> io::Result<(Option<Handle>, Option<Pipe>)> {
        match self {
            Self::Inherit => Ok((own.as_ref().map(clone_reader).transpose()?, None)),
            Self::Null => Ok((None, None)),
            Self::MakePipe => {
                let (reader, writer) = pipe::create().map_err(call_error)?;
                Ok((Some(reader.0), Some(Pipe::Writer(writer))))
            }
            Self::Pipe(Pipe::Reader(reader)) => Ok((Some(clone_reader(reader)?), None)),
            Self::Pipe(Pipe::Writer(_))
            | Self::ParentStdout
            | Self::ParentStderr
            | Self::InheritFile(_) => unsupported(),
        }
    }

    /// Come [`Self::reader`], per i flussi in cui il nuovo programma scrive.
    fn writer(&self, own: &Option<Writer>) -> io::Result<(Option<Handle>, Option<Pipe>)> {
        let own = match self {
            Self::Inherit => own,
            Self::ParentStdout => &environment().output,
            Self::ParentStderr => &environment().error,
            Self::Null => return Ok((None, None)),
            Self::MakePipe => {
                let (reader, writer) = pipe::create().map_err(call_error)?;
                return Ok((Some(writer.0), Some(Pipe::Reader(reader))));
            }
            Self::Pipe(Pipe::Writer(writer)) => {
                return Ok((Some(clone_writer(writer)?), None));
            }
            Self::Pipe(Pipe::Reader(_)) | Self::InheritFile(_) => return unsupported(),
        };
        Ok((own.as_ref().map(clone_writer).transpose()?, None))
    }
}

pub fn output(command: &mut Command) -> io::Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
    let (mut process, pipes) = command.spawn(Stdio::MakePipe, false)?;
    drop(pipes.stdin);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    match (pipes.stdout, pipes.stderr) {
        (Some(out), Some(err)) => read_output(out, &mut stdout, err, &mut stderr)?,
        (Some(out), None) => drop(out.read_to_end(&mut stdout)?),
        (None, Some(err)) => drop(err.read_to_end(&mut stderr)?),
        (None, None) => {}
    }
    Ok((process.wait()?, stdout, stderr))
}

impl From<ChildPipe> for Stdio {
    fn from(pipe: ChildPipe) -> Stdio {
        Stdio::Pipe(pipe)
    }
}

impl From<io::Stdout> for Stdio {
    fn from(_: io::Stdout) -> Stdio {
        Stdio::ParentStdout
    }
}

impl From<io::Stderr> for Stdio {
    fn from(_: io::Stderr) -> Stdio {
        Stdio::ParentStderr
    }
}

impl From<File> for Stdio {
    fn from(file: File) -> Stdio {
        Stdio::InheritFile(file)
    }
}

impl fmt::Debug for Command {
    // show all attributes
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            let mut debug_command = f.debug_struct("Command");
            debug_command.field("program", &self.program).field("args", &self.args);
            if !self.env.is_unchanged() {
                debug_command.field("env", &self.env);
            }

            if self.cwd.is_some() {
                debug_command.field("cwd", &self.cwd);
            }

            if self.stdin.is_some() {
                debug_command.field("stdin", &self.stdin);
            }
            if self.stdout.is_some() {
                debug_command.field("stdout", &self.stdout);
            }
            if self.stderr.is_some() {
                debug_command.field("stderr", &self.stderr);
            }

            debug_command.finish()
        } else {
            if let Some(ref cwd) = self.cwd {
                write!(f, "cd {cwd:?} && ")?;
            }
            if self.env.does_clear() {
                write!(f, "env -i ")?;
                // Altered env vars will be printed next, that should exactly work as expected.
            } else {
                // Removed env vars need the command to be wrapped in `env`.
                let mut any_removed = false;
                for (key, value_opt) in self.get_envs() {
                    if value_opt.is_none() {
                        if !any_removed {
                            write!(f, "env ")?;
                            any_removed = true;
                        }
                        write!(f, "-u {} ", key.to_string_lossy())?;
                    }
                }
            }
            // Altered env vars can just be added in front of the program.
            for (key, value_opt) in self.get_envs() {
                if let Some(value) = value_opt {
                    write!(f, "{}={value:?} ", key.to_string_lossy())?;
                }
            }
            if self.program != self.args[0] {
                write!(f, "[{:?}] ", self.program)?;
            }
            write!(f, "{:?}", self.args[0])?;

            for arg in &self.args[1..] {
                write!(f, " {:?}", arg)?;
            }
            Ok(())
        }
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub struct ExitStatus(Outcome);

impl Default for ExitStatus {
    fn default() -> Self {
        Self(Outcome::Exited(0))
    }
}

impl ExitStatus {
    pub fn exit_ok(&self) -> Result<(), ExitStatusError> {
        if self.0 == Outcome::Exited(0) { Ok(()) } else { Err(ExitStatusError(*self)) }
    }

    /// Assente se il programma non ha scelto di uscire.
    pub fn code(&self) -> Option<i32> {
        match self.0 {
            Outcome::Exited(code) => Some(code as i32),
            Outcome::Failed(_) | Outcome::Stopped => None,
        }
    }
}

impl fmt::Display for ExitStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Outcome::Exited(code) => write!(f, "exit code: {}", code as i32),
            Outcome::Failed(exception) => write!(f, "processor exception: {exception}"),
            Outcome::Stopped => f.write_str("stopped"),
        }
    }
}

/// Un esito diverso dal codice zero.
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub struct ExitStatusError(ExitStatus);

impl Into<ExitStatus> for ExitStatusError {
    fn into(self) -> ExitStatus {
        self.0
    }
}

impl ExitStatusError {
    pub fn code(self) -> Option<NonZero<i32>> {
        self.0.code().and_then(NonZero::new)
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub struct ExitCode(u8);

impl ExitCode {
    pub const SUCCESS: ExitCode = ExitCode(0);
    pub const FAILURE: ExitCode = ExitCode(1);

    pub fn as_i32(&self) -> i32 {
        self.0 as i32
    }
}

impl From<u8> for ExitCode {
    fn from(code: u8) -> Self {
        Self(code)
    }
}

pub struct Process(process::Process);

impl Process {
    /// Numero valido solo in questo programma: il sistema non ne ha uno comune.
    pub fn id(&self) -> u32 {
        self.0.0.raw() as u32
    }

    pub fn kill(&mut self) -> io::Result<()> {
        match self.try_wait()? {
            Some(_) => Ok(()),
            None => self.0.stop().map_err(call_error),
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        loop {
            if let Some(status) = self.try_wait()? {
                return Ok(status);
            }
            wait(&[&self.0.0], None).map_err(call_error)?;
        }
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.0.outcome().map(|outcome| outcome.map(ExitStatus)).map_err(call_error)
    }
}

pub struct CommandArgs<'a> {
    iter: crate::slice::Iter<'a, OsString>,
}

impl<'a> Iterator for CommandArgs<'a> {
    type Item = &'a OsStr;
    fn next(&mut self) -> Option<&'a OsStr> {
        self.iter.next().map(|os| &**os)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl<'a> ExactSizeIterator for CommandArgs<'a> {
    fn len(&self) -> usize {
        self.iter.len()
    }
    fn is_empty(&self) -> bool {
        self.iter.is_empty()
    }
}

impl<'a> fmt::Debug for CommandArgs<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter.clone()).finish()
    }
}

pub type ChildPipe = Pipe;

/// Legge insieme i due flussi: se uno si riempie il programma non resta fermo.
pub fn read_output(
    out: ChildPipe,
    stdout: &mut Vec<u8>,
    err: ChildPipe,
    stderr: &mut Vec<u8>,
) -> io::Result<()> {
    let (Pipe::Reader(out), Pipe::Reader(err)) = (out, err) else {
        return unsupported();
    };
    let mut buffer = [0; 4096];
    let (mut out, mut err) = (Some(out), Some(err));
    while let (Some(first), Some(second)) = (&out, &err) {
        let ready = wait(&[&first.0, &second.0], None).map_err(call_error)?;
        let (source, target) =
            if ready == 0 { (&mut out, &mut *stdout) } else { (&mut err, &mut *stderr) };
        match source.as_ref().map(|source| source.try_read(&mut buffer)) {
            Some(Ok(count)) if count > 0 => target.extend_from_slice(&buffer[..count]),
            Some(Err(CallError::Busy)) => {}
            Some(Err(error)) => return Err(call_error(error)),
            _ => *source = None,
        }
    }
    for (source, target) in [(out, stdout), (err, stderr)] {
        if let Some(source) = source {
            Pipe::Reader(source).read_to_end(target)?;
        }
    }
    Ok(())
}

/// Il sistema non dà ai programmi il proprio numero.
pub fn getpid() -> u32 {
    panic!("process identifiers are not available on this system")
}

//! Programmi letti dal disco per conto di un utente.

use core::time::Duration;

use nova_program::files::{Access, Error, FileError, Folder, Refusal};
use nova_program::startup::{Kind, STACK_PAGES, send};
use nova_rt::ipc::{Channel, Handle};
use nova_rt::pipe::{self, Reader};
use nova_rt::process::{self, Limits, Outcome, Process};
use nova_rt::{CallError, MAX_LOG};

use crate::Problem;
use crate::programs::{self, TRANSFER};
use crate::volumes::{APPLICATIONS, PROGRAMS, Volumes};
use nova_startup::stop;

/// Programma che chiede nome e password. Se manca si entra come ospite.
pub(crate) const LOGIN: &str = "accesso";
/// Programma avviato quando un utente entra.
pub(crate) const SESSION: &str = "sessione";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Ciò che un programma riceve, oltre alla cartella dei programmi in sola lettura.
pub(crate) struct Launch<'a> {
    pub(crate) name: &'static str,
    pub(crate) pages: u64,
    /// Limite che comprende i programmi che avvierà.
    pub(crate) threads: u32,
    /// Cartella personale, che vede come `/dati`.
    pub(crate) home: Option<Channel>,
    pub(crate) services: [Option<(&'a str, Channel)>; 17],
}

/// Programma letto dal disco: quello di accesso o la sessione di un utente.
pub(crate) struct Session {
    process: Process,
    /// Assente quando nessuno può più scriverci.
    output: Option<Reader>,
    line: [u8; MAX_LOG],
    length: usize,
}

impl Session {
    /// Avvia il programma, o restituisce `None` se non è sul disco.
    pub(crate) fn start(volumes: &Volumes, launch: Launch<'_>) -> Result<Option<Self>, Problem> {
        let mut folder = Folder::new(volumes.open(Access::READ, PROGRAMS)?, TRANSFER)?;
        let program = match programs::load(&mut folder, launch.name) {
            Err(Problem::File(Error::Refused(Refusal::File(FileError::NotFound)))) => {
                return Ok(None);
            }
            result => result?,
        };
        drop(folder);
        let programs = volumes.open(Access::READ, PROGRAMS)?;
        let applications = if volumes.are_separate() && !volumes.is_locked {
            Some(volumes.open(Access::READ, APPLICATIONS)?)
        } else {
            None
        };
        let (output, writer) = pipe::create()?;
        let error = writer.try_clone()?;

        let [near, far] = Channel::pair()?;
        let options = process::Launch {
            pages: launch.pages,
            stack_pages: STACK_PAGES,
            limits: Limits {
                threads: launch.threads,
                ..Limits::NONE
            },
            ..process::Launch::ORDINARY
        };
        let session = Self {
            process: program.start_with(&options, Some(far.0))?,
            output: Some(output),
            line: [0; MAX_LOG],
            length: 0,
        };
        let give = |kind, data: &str, handle: Option<Handle>| {
            send(&near, kind, data.as_bytes(), handle, TIMEOUT)
        };
        give(Kind::Argument, launch.name, None)?;
        give(Kind::Folder, "/programmi", Some(programs.0))?;
        if let Some(applications) = applications {
            // Copre la cartella con lo stesso percorso.
            give(
                Kind::Folder,
                "/programmi/applicazioni",
                Some(applications.0),
            )?;
        }
        if let Some(home) = launch.home {
            give(Kind::Folder, "/dati", Some(home.0))?;
            give(Kind::Directory, "/dati", None)?;
        }
        for (name, channel) in launch.services.into_iter().flatten() {
            give(Kind::Service, name, Some(channel.0))?;
        }
        give(Kind::Output, "", Some(writer.0))?;
        give(Kind::Error, "", Some(error.0))?;
        give(Kind::End, "", None)?;
        Ok(Some(session))
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        let output = self.output.as_ref().map(|output| &output.0);
        [&self.process.0].into_iter().chain(output)
    }

    pub(crate) fn outcome(&self) -> Option<Outcome> {
        self.process.outcome().ok().flatten()
    }

    /// Scrive nel registro ciò che la sessione ha prodotto, senza attendere altro.
    pub(crate) fn log_output(&mut self) {
        while let Some(output) = &self.output {
            match output.try_read(&mut self.line[self.length..]) {
                Err(CallError::Busy) => return,
                Ok(count) if count > 0 => self.length += count,
                _ => self.output = None,
            }
            while let Some(end) = self.line[..self.length].iter().position(|b| *b == b'\n') {
                log_line(&self.line[..end]);
                self.line.copy_within(end + 1..self.length, 0);
                self.length -= end + 1;
            }
            // Una riga troppo lunga si divide.
            if self.length == self.line.len() || self.output.is_none() {
                log_line(&self.line[..self.length]);
                self.length = 0;
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.outcome().is_none() {
            stop(&self.process);
        }
        self.log_output();
    }
}

fn log_line(line: &[u8]) {
    if !line.is_empty() {
        let text = str::from_utf8(line).unwrap_or("(testo non valido)");
        let _ = nova_rt::log(text);
    }
}

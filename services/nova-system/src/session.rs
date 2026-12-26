//! Primo programma letto dal disco.

use core::time::Duration;

use nova_program::files::{Access, Folder};
use nova_program::startup::{Kind, send};
use nova_rt::ipc::{Channel, Handle};
use nova_rt::pipe::{self, Reader};
use nova_rt::process::{Outcome, Process};
use nova_rt::{CallError, MAX_LOG};

use crate::Problem;
use crate::child::stop;
use crate::programs::{self, TRANSFER};
use crate::volumes::Volumes;

pub(crate) const NAME: &str = "sessione";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

pub(crate) struct Session {
    process: Process,
    /// Assente quando nessuno può più scriverci.
    output: Option<Reader>,
    line: [u8; MAX_LOG],
    length: usize,
}

impl Session {
    /// Consegna alla sessione solo due cartelle: i dati, e i programmi in sola lettura.
    pub(crate) fn start(volumes: &Volumes, pages: u64) -> Result<Self, Problem> {
        let mut folder = Folder::new(volumes.open(Access::READ, "programmi")?, TRANSFER)?;
        let program = programs::load(&mut folder, NAME)?;
        drop(folder);
        let data = volumes.open(Access::ALL, "dati")?;
        let programs = volumes.open(Access::READ, "programmi")?;
        let (output, writer) = pipe::create()?;
        let error = writer.try_clone()?;

        let [near, far] = Channel::pair()?;
        let session = Self {
            process: program.start(pages, [0; 2], Some(far.0))?,
            output: Some(output),
            line: [0; MAX_LOG],
            length: 0,
        };
        let give = |kind, data: &str, handle: Option<Handle>| {
            send(&near, kind, data.as_bytes(), handle, TIMEOUT)
        };
        give(Kind::Argument, NAME, None)?;
        give(Kind::Folder, "/dati", Some(data.0))?;
        give(Kind::Folder, "/programmi", Some(programs.0))?;
        give(Kind::Directory, "/dati", None)?;
        give(Kind::Output, "", Some(writer.0))?;
        give(Kind::Error, "", Some(error.0))?;
        give(Kind::End, "", None)?;
        Ok(session)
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

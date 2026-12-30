//! Lo stesso motore come normale programma per Linux, per le prove: non è isolato.

use std::env;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use nova_engine_protocol::{Command, Event, Size};

use crate::link::{Broken, Link, Outside, Replies};

const LIMIT: Duration = Duration::from_secs(60);

/// Vedere `Engine`, che esiste solo su NOVA OS.
pub struct Local {
    process: Child,
    link: Link,
    memory: File,
    path: PathBuf,
}

impl Local {
    /// `zone` è il nome del fuso orario. Per `connect` vedere [`Link::new`].
    pub fn start<N: Outside>(
        program: &Path,
        zone: &str,
        size: Size,
        connect: impl FnOnce(Replies) -> io::Result<N>,
    ) -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("nova-motore-{}-{number}", std::process::id()));
        fs::write(&path, "")?;
        let mut process = Process::new(program)
            .arg(&path)
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .env("EGL_PLATFORM", "surfaceless")
            // Come in NOVA OS, mancano i dati dei fusi orari: il motore usa i propri.
            .env("TZ", zone)
            .env("TZDIR", "/dev/null")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let (Some(input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
            unreachable!("ingresso e uscita sono stati chiesti");
        };
        let mut engine = Self {
            link: Link::new(output, input, LIMIT, || {}, connect)?,
            process,
            memory: File::open(&path)?,
            path,
        };
        let sent = engine.send(Command::Resize(size));
        sent.map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(engine)
    }

    pub fn send(&mut self, command: Command) -> Result<(), Broken> {
        self.link.send(command)
    }

    pub fn next(&mut self, timeout: Duration) -> Result<Option<Event>, Broken> {
        self.link.next(timeout)
    }

    pub fn take_image(&mut self, size: Size, target: &mut Vec<u8>) -> Result<(), Broken> {
        target.resize(size.length(), 0);
        let read = self.memory.read_exact_at(target, 0);
        // La memoria vera ha una dimensione: qui un'immagine troppo grande è un file troppo corto.
        read.map_err(|_| Broken::Format)?;
        self.send(Command::Taken)
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        // Può essere già finito.
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = fs::remove_file(&self.path);
    }
}

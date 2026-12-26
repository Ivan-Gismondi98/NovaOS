//! Controlli che procedono mentre la macchina virtuale è accesa, al passo con i suoi messaggi.

use std::fs;
use std::path::Path;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::Error;

pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Funzione che riceve la cartella di lavoro, il log e l'istante entro cui terminare.
pub(crate) type Function = fn(&Path, &Path, Instant) -> Result<(), Error>;

/// Controllo in corso, in un altro thread.
pub(crate) struct Check(JoinHandle<Result<(), String>>);

impl Check {
    pub(crate) fn start(
        function: Function,
        directory: &Path,
        log: &Path,
        timeout: Duration,
    ) -> Self {
        let (directory, log) = (directory.to_owned(), log.to_owned());
        Self(thread::spawn(move || {
            let end = Instant::now() + timeout;
            function(&directory, &log, end).map_err(|error| error.to_string())
        }))
    }

    /// Attende la fine, che segue quella di QEMU.
    pub(crate) fn finish(self) -> Result<(), String> {
        self.0
            .join()
            .unwrap_or_else(|_| Err("controllo interrotto".into()))
    }
}

/// Attende un messaggio della macchina virtuale.
pub(crate) fn wait_for(log: &Path, message: &str, end: Instant) -> Result<(), Error> {
    wait_count(log, message, 1, end)
}

/// Attende che un messaggio sia comparso `count` volte.
pub(crate) fn wait_count(
    log: &Path,
    message: &str,
    count: usize,
    end: Instant,
) -> Result<(), Error> {
    loop {
        let output = fs::read(log).unwrap_or_default();
        let found = String::from_utf8_lossy(&output).matches(message).count();
        if found >= count {
            return Ok(());
        }
        if Instant::now() >= end {
            return Err(format!("\"{message}\" comparso {found} volte su {count}").into());
        }
        thread::sleep(POLL_INTERVAL);
    }
}

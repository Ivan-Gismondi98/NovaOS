//! Comandi per QEMU mentre la macchina virtuale è accesa: un oggetto JSON per riga, su un socket locale.

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

/// Socket dei comandi, creato da QEMU.
pub(crate) fn path(directory: &Path) -> PathBuf {
    directory.join("comandi.sock")
}

pub(crate) struct Qmp {
    stream: UnixStream,
    answers: BufReader<UnixStream>,
}

impl Qmp {
    pub(crate) fn connect(path: &Path) -> io::Result<Self> {
        let stream = UnixStream::connect(path)?;
        let mut answers = BufReader::new(stream.try_clone()?);
        // QEMU si presenta per primo.
        answers.read_line(&mut String::new())?;
        let mut qmp = Self { stream, answers };
        qmp.ask(r#"{"execute":"qmp_capabilities"}"#)?;
        Ok(qmp)
    }

    /// Esegue un comando, ne attende la fine e restituisce la riga della risposta.
    pub(crate) fn ask(&mut self, command: &str) -> io::Result<String> {
        writeln!(self.stream, "{command}")?;
        let mut line = String::new();
        // Possono esserci avvisi prima della risposta.
        while !line.contains("\"return\"") {
            line.clear();
            if self.answers.read_line(&mut line)? == 0 || line.contains("\"error\"") {
                return Err(io::Error::other(format!("QMP: {command}: {line}")));
            }
        }
        Ok(line)
    }
}

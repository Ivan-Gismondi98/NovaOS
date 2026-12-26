use nova_rt::MAX_LOG;
use nova_rt::pipe::Writer;

use crate::io;
use crate::sys::pal::{call_error, environment};

pub struct Stdin;
pub struct Stdout;
pub struct Stderr;

impl Stdin {
    pub const fn new() -> Self {
        Self
    }
}

impl io::Read for Stdin {
    /// Senza un flusso di ingresso i dati sono già finiti.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match &environment().input {
            Some(input) => input.read(buf).map_err(call_error),
            None => Ok(0),
        }
    }
}

/// Senza un flusso di uscita i dati si perdono, come per una finestra chiusa.
fn write(target: &Option<Writer>, buf: &[u8]) -> io::Result<usize> {
    match target {
        Some(output) => output.write(buf).map_err(call_error),
        None => Ok(buf.len()),
    }
}

impl Stdout {
    pub const fn new() -> Self {
        Self
    }
}

impl io::Write for Stdout {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        write(&environment().output, buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Stderr {
    pub const fn new() -> Self {
        Self
    }
}

impl io::Write for Stderr {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        write(&environment().error, buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub const STDIN_BUF_SIZE: usize = crate::sys::io::DEFAULT_BUF_SIZE;

pub fn is_ebadf(_: &io::Error) -> bool {
    false
}

/// Destinazione del messaggio di un panic: gli errori del programma o, se mancano, il registro del
/// kernel. Altrimenti non resterebbe traccia del motivo.
pub fn panic_output() -> Option<impl io::Write> {
    Some(PanicOutput)
}

struct PanicOutput;

impl io::Write for PanicOutput {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if environment().error.is_some() {
            return Stderr.write(buf);
        }
        for line in buf.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()) {
            for part in line.chunks(MAX_LOG) {
                // Il kernel accetta solo testo senza caratteri di controllo.
                let mut text = [b' '; MAX_LOG];
                for (target, byte) in text.iter_mut().zip(part) {
                    *target = if (b' '..=b'~').contains(byte) { *byte } else { b'?' };
                }
                let _ = nova_rt::log(str::from_utf8(&text[..part.len()]).unwrap_or_default());
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

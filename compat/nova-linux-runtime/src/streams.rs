//! Flussi di ingresso, uscita ed errori.

use nova_linux_abi::Errno;
use nova_rt::CallError;
use nova_rt::pipe::{Reader, Writer};

pub(crate) enum Stream {
    /// Come `/dev/null`: chi ha avviato il programma non lo ha collegato.
    Nothing,
    Reader(Reader),
    Writer(Writer),
    Closed,
}

/// Descrittori 0, 1 e 2.
pub(crate) struct Streams(pub(crate) [Stream; 3]);

impl Streams {
    pub(crate) fn get(&self, file: u64) -> Result<&Stream, Errno> {
        let stream = usize::try_from(file).ok().and_then(|file| self.0.get(file));
        match stream {
            None | Some(Stream::Closed) => Err(Errno::BadFile),
            Some(stream) => Ok(stream),
        }
    }

    pub(crate) fn close(&mut self, file: u64) -> Result<(), Errno> {
        self.get(file)?;
        // `get` ha controllato il numero.
        self.0[file as usize] = Stream::Closed;
        Ok(())
    }

    pub(crate) fn read(&self, file: u64, target: &mut [u8]) -> Result<usize, Errno> {
        match self.get(file)? {
            Stream::Reader(_) if target.is_empty() => Ok(0),
            Stream::Reader(reader) => reader.read(target).map_err(|_| Errno::Io),
            Stream::Nothing => Ok(0),
            Stream::Writer(_) | Stream::Closed => Err(Errno::BadFile),
        }
    }

    /// Scrive tutto, come un flusso che può attendere.
    pub(crate) fn write(&self, file: u64, source: &[u8]) -> Result<usize, Errno> {
        let writer = match self.get(file)? {
            Stream::Writer(writer) => writer,
            Stream::Nothing => return Ok(source.len()),
            Stream::Reader(_) | Stream::Closed => return Err(Errno::BadFile),
        };
        let mut position = 0;
        while position < source.len() {
            match writer.write(&source[position..]) {
                Ok(count) => position += count,
                Err(_) if position > 0 => break,
                Err(CallError::Closed) => return Err(Errno::Pipe),
                Err(_) => return Err(Errno::Io),
            }
        }
        Ok(position)
    }

    /// Avvisa chi ha avviato il programma, se può.
    pub(crate) fn report(&self, text: &str) {
        for part in ["nova-linux: ", text, "\n"] {
            let _ = self.write(2, part.as_bytes());
        }
    }
}

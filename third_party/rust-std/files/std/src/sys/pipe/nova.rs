#![unstable(reason = "not public", issue = "none", feature = "nova_pipe")]

use nova_rt::pipe::{self, Reader, Writer};

use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut, Read};
use crate::sys::pal::{call_error, unsupported};

/// Capo di un flusso di byte.
#[derive(Debug)]
pub enum Pipe {
    Reader(Reader),
    Writer(Writer),
}

pub fn pipe() -> io::Result<(Pipe, Pipe)> {
    let (reader, writer) = pipe::create().map_err(call_error)?;
    Ok((Pipe::Reader(reader), Pipe::Writer(writer)))
}

impl Pipe {
    pub fn try_clone(&self) -> io::Result<Self> {
        match self {
            Self::Reader(reader) => reader.try_clone().map(Self::Reader),
            Self::Writer(writer) => writer.try_clone().map(Self::Writer),
        }
        .map_err(call_error)
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Reader(reader) => reader.read(buf).map_err(call_error),
            Self::Writer(_) => unsupported(),
        }
    }

    pub fn read_buf(&self, buf: BorrowedCursor<'_, u8>) -> io::Result<()> {
        io::default_read_buf(|buf| self.read(buf), buf)
    }

    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        io::default_read_vectored(|buf| self.read(buf), bufs)
    }

    pub fn is_read_vectored(&self) -> bool {
        false
    }

    pub fn read_to_end(&self, buf: &mut Vec<u8>) -> io::Result<usize> {
        io::default_read_to_end(&mut &*self, buf, None)
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Reader(_) => unsupported(),
            Self::Writer(writer) => writer.write(buf).map_err(call_error),
        }
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|buf| self.write(buf), bufs)
    }

    pub fn is_write_vectored(&self) -> bool {
        false
    }
}

impl Read for &Pipe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        Pipe::read(self, buf)
    }
}

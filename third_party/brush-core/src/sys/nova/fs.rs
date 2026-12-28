//! Filesystem utilities for NOVA OS.

use std::io::{Read, Result, Write};

use crate::error;
use crate::openfiles::{OpenFile, Stream};

#[path = "../wasm/fs.rs"]
mod base;
pub use base::*;

/// NOVA OS has no null device: this one exists only inside the shell.
struct Null;

impl Read for Null {
    fn read(&mut self, _buffer: &mut [u8]) -> Result<usize> {
        Ok(0)
    }
}

impl Write for Null {
    fn write(&mut self, content: &[u8]) -> Result<usize> {
        Ok(content.len())
    }

    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

impl Stream for Null {
    fn clone_box(&self) -> Box<dyn Stream> {
        Box::new(Self)
    }
}

/// Opens a null file that will discard all I/O.
#[allow(clippy::unnecessary_wraps, reason = "matches the other platforms")]
pub fn open_null_file() -> std::result::Result<OpenFile, error::Error> {
    Ok(OpenFile::Stream(Box::new(Null)))
}

/// Handles `/dev/null`.
pub fn try_open_special_file(path: &std::path::Path) -> Option<Result<OpenFile>> {
    (path == std::path::Path::new("/dev/null")).then(|| Ok(OpenFile::Stream(Box::new(Null))))
}

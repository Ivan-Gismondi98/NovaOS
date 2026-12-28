use nova_program::files::{FileError, Refusal};
use nova_rt::CallError;

use crate::sys::pal::FIRST_FILE_ERROR;
use crate::{fmt, io};

/// Ogni chiamata restituisce il proprio errore: non esiste un "ultimo errore" del thread.
pub fn errno() -> io::RawOsError {
    0
}

pub fn is_interrupted(_: io::RawOsError) -> bool {
    false
}

pub fn decode_error_kind(code: io::RawOsError) -> io::ErrorKind {
    describe(code).0
}

pub fn format_error(code: io::RawOsError, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(describe(code).1)
}

fn describe(code: io::RawOsError) -> (io::ErrorKind, &'static str) {
    use io::ErrorKind::*;

    if let Ok(byte) = u8::try_from(code.wrapping_sub(FIRST_FILE_ERROR)) {
        return match Refusal::from_byte(byte) {
            Some(Refusal::Denied) => (PermissionDenied, "permission denied"),
            Some(Refusal::Limit) => (QuotaExceeded, "too many open files or connections"),
            Some(Refusal::Closed) => (InvalidInput, "file is not open"),
            Some(Refusal::Busy) => (WouldBlock, "file locked by another program"),
            Some(Refusal::Request) => (InvalidInput, "request refused by the file service"),
            Some(Refusal::File(error)) => match error {
                FileError::NotFound => (NotFound, "file or directory not found"),
                FileError::Exists => (AlreadyExists, "file already exists"),
                FileError::NotDirectory => (NotADirectory, "not a directory"),
                FileError::IsDirectory => (IsADirectory, "is a directory"),
                FileError::NotEmpty => (DirectoryNotEmpty, "directory not empty"),
                FileError::Invalid => (InvalidFilename, "invalid file name"),
                FileError::TooLarge => (FileTooLarge, "file too large"),
                FileError::Full => (StorageFull, "no space left on disk"),
                FileError::Memory => (OutOfMemory, "file service out of memory"),
                FileError::ReadOnly => (ReadOnlyFilesystem, "read-only filesystem"),
                FileError::Unsupported => (Unsupported, "not supported by the filesystem"),
                FileError::Damaged => (InvalidData, "filesystem is damaged"),
                FileError::Device => (Other, "disk error"),
            },
            None => (Uncategorized, "unknown file error"),
        };
    }
    let known = |error: CallError| error as i32 == code;
    match () {
        _ if known(CallError::Rights) => (PermissionDenied, "handle does not grant this right"),
        _ if known(CallError::Revoked) => (PermissionDenied, "access has been revoked"),
        _ if known(CallError::Memory) => (OutOfMemory, "process memory limit reached"),
        _ if known(CallError::Limit) => (QuotaExceeded, "too many handles or objects"),
        _ if known(CallError::Busy) => (WouldBlock, "resource temporarily unavailable"),
        _ if known(CallError::Closed) => (BrokenPipe, "the other end is closed"),
        _ if known(CallError::TimedOut) => (TimedOut, "timed out"),
        _ if known(CallError::Unavailable) => (Unsupported, "not available on this machine"),
        _ if known(CallError::Program) => (InvalidData, "not a valid program"),
        _ if known(CallError::Argument) => (InvalidInput, "invalid argument"),
        _ if known(CallError::Address) => (InvalidInput, "invalid address"),
        _ if known(CallError::Handle) => (InvalidInput, "invalid handle"),
        _ if known(CallError::Size) => (InvalidInput, "invalid size"),
        _ => (Uncategorized, "unknown error"),
    }
}

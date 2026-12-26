use crate::ffi::{OsStr, OsString};
use crate::path::{Path, PathBuf};
use crate::sys::fs::{metadata, normalize};
use crate::sys::pal::{environment, unsupported};
use crate::{fmt, io, iter, slice};

const SEPARATOR: u8 = b':';

pub type SplitPaths<'a> = iter::Map<slice::Split<'a, u8, fn(&u8) -> bool>, fn(&'a [u8]) -> PathBuf>;

pub fn split_paths(paths: &OsStr) -> SplitPaths<'_> {
    fn is_separator(byte: &u8) -> bool {
        *byte == SEPARATOR
    }
    fn path(bytes: &[u8]) -> PathBuf {
        // SAFETY: su questo sistema `OsStr` contiene byte qualsiasi.
        PathBuf::from(unsafe { OsStr::from_encoded_bytes_unchecked(bytes) })
    }
    paths.as_encoded_bytes().split(is_separator as fn(&u8) -> bool).map(path as fn(&[u8]) -> _)
}

#[derive(Debug)]
pub struct JoinPathsError;

pub fn join_paths<I, T>(paths: I) -> Result<OsString, JoinPathsError>
where
    I: Iterator<Item = T>,
    T: AsRef<OsStr>,
{
    let mut joined = OsString::new();
    for (index, path) in paths.enumerate() {
        let path = path.as_ref();
        if path.as_encoded_bytes().contains(&SEPARATOR) {
            return Err(JoinPathsError);
        }
        if index > 0 {
            joined.push(":");
        }
        joined.push(path);
    }
    Ok(joined)
}

impl fmt::Display for JoinPathsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("path segment contains separator `:`")
    }
}

impl crate::error::Error for JoinPathsError {}

/// Il programma non sa da quale file proviene.
pub fn current_exe() -> io::Result<PathBuf> {
    unsupported()
}

pub fn getcwd() -> io::Result<PathBuf> {
    Ok(environment().directory.read().unwrap().clone())
}

pub fn chdir(path: &Path) -> io::Result<()> {
    if !metadata(path)?.file_type().is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let mut directory = environment().directory.write().unwrap();
    *directory = normalize(&directory, path);
    Ok(())
}

pub fn temp_dir() -> PathBuf {
    variable("TMPDIR").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
}

pub fn home_dir() -> Option<PathBuf> {
    variable("HOME").map(PathBuf::from)
}

fn variable(name: &str) -> Option<OsString> {
    crate::env::var_os(name).filter(|value| !value.is_empty())
}

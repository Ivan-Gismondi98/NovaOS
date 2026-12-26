pub use super::common::Env;
use crate::ffi::{OsStr, OsString};
use crate::io;
use crate::sys::pal::environment;

pub fn env() -> Env {
    let variables = environment().variables.read().unwrap();
    Env::new(variables.iter().map(|(name, value)| (name.clone(), value.clone())).collect())
}

pub fn getenv(name: &OsStr) -> Option<OsString> {
    environment().variables.read().unwrap().get(name).cloned()
}

pub unsafe fn setenv(name: &OsStr, value: &OsStr) -> io::Result<()> {
    check(name)?;
    environment().variables.write().unwrap().insert(name.to_owned(), value.to_owned());
    Ok(())
}

pub unsafe fn unsetenv(name: &OsStr) -> io::Result<()> {
    check(name)?;
    environment().variables.write().unwrap().remove(name);
    Ok(())
}

/// Un nome con `=` dopo il primo byte arriverebbe diverso ai programmi avviati da questo.
pub(crate) fn check(name: &OsStr) -> io::Result<()> {
    let name = name.as_encoded_bytes();
    if name.is_empty() || name[1..].contains(&b'=') {
        return Err(io::const_error!(io::ErrorKind::InvalidInput, "invalid variable name"));
    }
    Ok(())
}

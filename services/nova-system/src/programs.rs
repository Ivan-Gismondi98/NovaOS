//! File letti per intero dal volume di sistema.

use alloc::vec::Vec;

use nova_program::files::{Folder, Options};
use nova_rt::CallError;
use nova_rt::process::Program;

use crate::Problem;

/// Memoria per i contenuti dei file letti da una cartella.
pub(crate) const TRANSFER: usize = 1 << 18;
/// Limite del kernel, che di ogni programma conserva una copia.
const MAX_PROGRAM: u64 = 8 << 20;

pub(crate) fn load(folder: &mut Folder, path: &str) -> Result<Program, Problem> {
    let content = read(folder, path, MAX_PROGRAM)?;
    Ok(Program::from_file(&content)?)
}

/// Contenuto di un file, che non può superare `limit` byte.
pub(crate) fn read(folder: &mut Folder, path: &str, limit: u64) -> Result<Vec<u8>, Problem> {
    let (file, info) = folder.open(Options::READ, path.as_bytes())?;
    let content = read_open(folder, file, info.length, limit);
    folder.close(file)?;
    content
}

fn read_open(folder: &mut Folder, file: u32, length: u64, limit: u64) -> Result<Vec<u8>, Problem> {
    if length > limit {
        return Err(CallError::Size.into());
    }
    let length = length as usize;
    let mut content = Vec::new();
    content
        .try_reserve_exact(length)
        .map_err(|_| CallError::Memory)?;
    content.resize(length, 0);
    let mut position = 0;
    while position < length {
        match folder.read(file, position as u64, &mut content[position..])? {
            0 => return Err(CallError::Size.into()),
            count => position += count,
        }
    }
    Ok(content)
}

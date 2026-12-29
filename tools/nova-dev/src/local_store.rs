//! Archivio di RustyStore per NOVA OS da usare: contiene le applicazioni che si preparano su questo computer, e lo vede
//! solo la sua macchina virtuale. Niente passa dalla rete.
//!
//! Risponde a un indirizzo che esiste solo dentro QEMU, quindi per NOVA OS è nella rete locale: il RustyStore di quel
//! disco può chiedere anche quel permesso.

use std::fs;
use std::path::{Path, PathBuf};

use nova_package::SecretKey;

use crate::{Error, claude_code, crafts, repository, vm};

const NAME: &str = "Questo computer";
/// Lo stesso indirizzo della rete di prova di QEMU.
const HOST: &str = "10.0.2.100";
const DAYS: u32 = 30;
/// Si aggiunge al manifesto di RustyStore.
pub(crate) const PERMISSION: &str =
    "permesso = rete-locale: Scaricare le applicazioni preparate su questo computer.\n";

/// Accanto alla cartella del disco: si aggiorna a ogni avvio, anche quando il disco resta quello di prima.
fn path(directory: &Path) -> PathBuf {
    directory.with_extension("archivio")
}

/// Chi firma l'elenco. È una chiave di prova, come quella dei pacchetti.
fn key() -> SecretKey {
    SecretKey::new(&[3; 32])
}

/// Prepara l'archivio con i pacchetti pronti, e restituisce i nomi dei file. Senza pacchetti l'archivio non c'è.
pub(crate) fn prepare(directory: &Path) -> Result<Vec<String>, Error> {
    let folder = path(directory);
    fs::create_dir_all(&folder)?;
    for file in fs::read_dir(&folder)? {
        let file = file?.path();
        // L'elenco resta: il prossimo deve avere un numero più alto, o RustyStore lo rifiuta.
        if file.extension() == Some("nova".as_ref())
            && file.file_name() != Some(nova_repository::FILE.as_ref())
        {
            fs::remove_file(file)?;
        }
    }
    let mut names = Vec::new();
    for package in crafts::packages().chain(claude_code::package()) {
        let name = package.file_name().ok_or("pacchetto senza nome")?;
        // Un collegamento: i pacchetti occupano centinaia di megabyte.
        fs::hard_link(&package, folder.join(name))?;
        names.push(name.to_string_lossy().into_owned());
    }
    if names.is_empty() {
        fs::remove_dir_all(folder)?;
    } else {
        repository::write(&folder, NAME, DAYS, &key())?;
    }
    Ok(names)
}

/// File degli archivi di RustyStore, che contiene già questo.
pub(crate) fn settings() -> String {
    format!(
        "nova-archivi 1\n{} 0 http://{HOST}/archivio {NAME}\n",
        key().public()
    )
}

/// Rete di QEMU. Se l'archivio c'è, per ogni connessione QEMU avvia di nuovo questo programma, che risponde con un file.
pub(crate) fn network(directory: &Path) -> Result<String, Error> {
    let folder = path(directory);
    if !folder.exists() {
        return Ok("user,id=rete0".into());
    }
    let program = std::env::current_exe()?;
    let command = format!("'{}' respond '{}'", program.display(), folder.display());
    let command = vm::option_value(Path::new(&command))?;
    Ok(format!(
        "user,id=rete0,guestfwd=tcp:{HOST}:80-cmd:{command}"
    ))
}

//! Archivio di RustyStore per NOVA OS da usare: contiene le applicazioni che si preparano su questo computer, e lo vede
//! solo la sua macchina virtuale. Niente passa dalla rete.
//!
//! Risponde a un indirizzo che esiste solo dentro QEMU, quindi per NOVA OS è nella rete locale: il RustyStore di quel
//! disco può chiedere anche quel permesso.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

use nova_package::SecretKey;

use crate::{Error, claude_code, crafts, intelligence, repository, vm};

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

/// I pacchetti preparati da ogni copia del repository su questo computer. Chi apre NOVA OS da un'altra cartella deve
/// trovare le stesse applicazioni.
fn shared() -> Option<PathBuf> {
    let home = env::var_os("HOME")?;
    Some(Path::new(&home).join(".local/share/nova-os/pacchetti"))
}

/// Mette un file in una cartella al posto di quello con lo stesso nome. È un collegamento, quando si può: i pacchetti
/// occupano centinaia di megabyte.
fn place(file: &Path, folder: &Path) -> Result<(), Error> {
    let target = folder.join(file.file_name().ok_or("pacchetto senza nome")?);
    match fs::remove_file(&target) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    if fs::hard_link(file, &target).is_err() {
        fs::copy(file, target)?;
    }
    Ok(())
}

/// I pacchetti di questa copia del repository, e quelli che ha preparato solo un'altra.
fn packages(own: Vec<PathBuf>, shared: &Path) -> Result<Vec<PathBuf>, Error> {
    fs::create_dir_all(shared)?;
    for package in &own {
        place(package, shared)?;
    }
    let mut all = own;
    for file in fs::read_dir(shared)? {
        let file = file?.path();
        let is_known = all.iter().any(|own| own.file_name() == file.file_name());
        if file.extension() == Some("nova".as_ref()) && !is_known {
            all.push(file);
        }
    }
    Ok(all)
}

/// Prepara l'archivio con i pacchetti pronti, e restituisce i nomi dei file. C'è anche se è vuoto: RustyStore lo dice,
/// invece di attendere una risposta.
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
    let mut own: Vec<PathBuf> = crafts::packages()
        .chain(claude_code::package())
        .chain(intelligence::package())
        .collect();
    if let Some(shared) = shared() {
        own = packages(own, &shared)?;
    }
    for package in own {
        place(&package, &folder)?;
        let name = package.file_name().unwrap_or_default();
        names.push(name.to_string_lossy().into_owned());
    }
    names.sort();
    repository::write(&folder, NAME, DAYS, &key())?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_of_other_copies_are_found() {
        let root = env::temp_dir().join(format!("nova-pacchetti-{}", std::process::id()));
        let shared = root.join("comuni");
        let names = |packages: Vec<PathBuf>| {
            let mut names: Vec<_> = (packages.iter())
                .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        let own = |copy: &str, name: &str| {
            let folder = root.join(copy);
            fs::create_dir_all(&folder).unwrap();
            let path = folder.join(name);
            fs::write(&path, copy).unwrap();
            path
        };
        let first = vec![own("prima", "a.nova"), own("prima", "b.nova")];
        assert_eq!(
            names(packages(first, &shared).unwrap()),
            ["a.nova", "b.nova"]
        );
        // Vale il pacchetto della propria copia, e poi anche per le altre.
        let second = vec![own("seconda", "b.nova")];
        assert_eq!(
            names(packages(second, &shared).unwrap()),
            ["a.nova", "b.nova"]
        );
        let third = packages(Vec::new(), &shared).unwrap();
        let newest = third.iter().find(|path| path.ends_with("b.nova")).unwrap();
        assert_eq!(fs::read(newest).unwrap(), b"seconda");
        assert_eq!(fs::read(root.join("prima/b.nova")).unwrap(), b"prima");
        fs::remove_dir_all(root).unwrap();
    }
}

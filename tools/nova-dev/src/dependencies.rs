//! Controllo delle librerie esterne: vulnerabilità note, licenze e provenienza con cargo-deny, e inventario in `LICENSES/`.

use std::process::Command;

use crate::{Error, progress};

/// Progetti del sistema con un proprio elenco di librerie.
pub(crate) const PROJECTS: [&str; 7] = [
    ".",
    "graphics",
    "intelligence/nova-model-runner",
    "terminal/nova-brush",
    "third_party/hexyl",
    "voice/nova-natural-voice",
    "voice/nova-voice",
];
/// Il motore di NOVA Browser, che non fa parte del sistema e si installa a parte.
pub(crate) const ENGINE: &str = "browser/nova-engine";
const INSTALL: &str = "cargo install --locked cargo-deny --version 0.22.3";

/// Scarica l'elenco delle vulnerabilità note, quindi serve la rete.
pub(crate) fn check() -> Result<(), Error> {
    let root = progress::root();
    let is_installed = Command::new("cargo-deny").arg("--version").output();
    if !is_installed.is_ok_and(|output| output.status.success()) {
        return Err(format!("manca cargo-deny: {INSTALL}").into());
    }
    let mut failed = Vec::new();
    for project in PROJECTS.into_iter().chain([ENGINE]) {
        println!("Librerie di {project}");
        let status = Command::new("cargo-deny")
            .arg("--locked")
            .arg("--manifest-path")
            .arg(root.join(project).join("Cargo.toml"))
            .arg("--config")
            .arg(root.join("deny.toml"))
            .arg("check")
            .status()?;
        if !status.success() {
            failed.push(project);
        }
    }
    if failed.is_empty() {
        return Ok(());
    }
    Err(format!("librerie da controllare in: {}", failed.join(", ")).into())
}

/// Nome e versione delle librerie esterne di un `Cargo.lock`.
pub(crate) fn libraries(lock: &str) -> Vec<(String, String)> {
    let packages = lock.split("[[package]]").skip(1);
    let library = |package: &str| {
        let value = |key: &str| {
            let start = format!("{key} = \"");
            let mut lines = package.lines();
            lines.find_map(|line| Some(line.strip_prefix(&start)?.strip_suffix('"')?.to_owned()))
        };
        value("source")?;
        Some((value("name")?, value("version")?))
    };
    packages.filter_map(library).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::{fs, slice};

    use super::*;

    /// Voci delle tabelle: nome tra apici inversi nella prima colonna, versione nella seconda.
    fn entries(table: &str) -> impl Iterator<Item = (String, String)> {
        table.lines().filter_map(|line| {
            let mut cells = line.strip_prefix('|')?.split('|').map(str::trim);
            let name = cells.next()?.strip_prefix('`')?.strip_suffix('`')?;
            Some((name.to_owned(), cells.next()?.to_owned()))
        })
    }

    #[test]
    fn every_library_is_in_the_inventory() {
        let root = progress::root();
        let mut inventory = BTreeSet::new();
        for file in fs::read_dir(root.join("LICENSES")).unwrap() {
            let table = fs::read_to_string(file.unwrap().path()).unwrap();
            inventory.extend(entries(&table));
        }
        for project in PROJECTS.into_iter().chain([ENGINE]) {
            let lock = fs::read_to_string(root.join(project).join("Cargo.lock")).unwrap();
            let libraries = libraries(&lock);
            assert!(!libraries.is_empty(), "{project}");
            let missing: Vec<_> = libraries
                .iter()
                .filter(|library| !inventory.contains(library))
                .collect();
            assert!(
                missing.is_empty(),
                "{project}: librerie da aggiungere a LICENSES: {missing:?}"
            );
        }
    }

    #[test]
    fn inventories_are_read() {
        let lock = "version = 4\n\n[[package]]\nname = \"nostra\"\nversion = \"0.0.0\"\n\n\
                    [[package]]\nname = \"altrui\"\nversion = \"1.2.3\"\nsource = \"registry\"\n";
        let altrui = ("altrui".to_owned(), "1.2.3".to_owned());
        assert_eq!(libraries(lock), slice::from_ref(&altrui));
        let table = "| Componente | Versione |\n|---|---|\n| `altrui` | 1.2.3 | MIT |\n";
        assert_eq!(entries(table).collect::<Vec<_>>(), [altrui]);
    }
}

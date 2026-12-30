//! Moduli di Node.js disposti senza collegamenti, che i pacchetti di NOVA OS non contengono.
//!
//! `pnpm` tiene ogni modulo una volta sola in `node_modules/.pnpm/<modulo>@<versione>/node_modules/<modulo>`, con
//! accanto i collegamenti a ciò che gli serve. Qui ogni modulo va direttamente in `node_modules`, dove lo trovano
//! tutti; una seconda versione va dentro chi la usa, come fa `npm`. I file non cambiano.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::Error;

const MODULES: &str = "node_modules";
const STORE: &str = ".pnpm";

/// Copia `from` in `to`, che non esiste ancora, disponendo i moduli.
pub(crate) fn copy(from: &Path, to: &Path) -> Result<(), Error> {
    let modules = Modules::read(&from.join(MODULES))?;
    modules.copy(from, to)?;
    for (name, module) in &modules.main {
        modules.place(module, &to.join(MODULES).join(name), &mut Vec::new())?;
    }
    Ok(())
}

struct Modules {
    /// Per ogni nome, la versione che va in `node_modules`.
    main: BTreeMap<PathBuf, PathBuf>,
}

/// I moduli in una cartella `node_modules`: nome, che può avere davanti quello del gruppo, e cartella.
fn list(folder: &Path) -> Result<Vec<(PathBuf, PathBuf)>, Error> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if text.starts_with('@') {
            for inner in fs::read_dir(entry.path())? {
                let inner = inner?;
                found.push((Path::new(&name).join(inner.file_name()), inner.path()));
            }
        } else if !text.starts_with('.') && entry.path().is_dir() {
            found.push((name.into(), entry.path()));
        }
    }
    found.sort();
    Ok(found)
}

impl Modules {
    fn read(folder: &Path) -> Result<Self, Error> {
        let mut main = BTreeMap::new();
        for (name, path) in list(folder)? {
            main.insert(name, path.canonicalize()?);
        }
        let mut stored: Vec<_> = fs::read_dir(folder.join(STORE))?
            .map(|entry| Ok(entry?.path().join(MODULES)))
            .collect::<Result<_, Error>>()?;
        // Tra più versioni vince l'ultima in ordine: quale sia conta solo per lo spazio.
        stored.sort();
        for folder in stored.into_iter().rev() {
            for (name, path) in list(&folder)? {
                if !path.is_symlink() {
                    main.entry(name).or_insert(path.canonicalize()?);
                }
            }
        }
        Ok(Self { main })
    }

    /// Copia una cartella. Un collegamento diventa il modulo che indica, a meno che si trovi già in `node_modules`.
    fn copy(&self, from: &Path, to: &Path) -> Result<(), Error> {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let (path, target) = (entry.path(), to.join(entry.file_name()));
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                self.link(&path, &target, &mut Vec::new())?;
            } else if kind.is_file() {
                fs::copy(&path, &target)?;
            } else if entry.file_name() != STORE {
                self.copy(&path, &target)?;
            }
        }
        Ok(())
    }

    fn link(&self, link: &Path, to: &Path, users: &mut Vec<PathBuf>) -> Result<(), Error> {
        let module = link.canonicalize()?;
        let is_main = self.main.values().any(|main| *main == module);
        if is_main || users.contains(&module) {
            return Ok(());
        }
        if !module.is_dir() {
            return Err(format!("collegamento inatteso: {}", link.display()).into());
        }
        self.place(&module, to, users)
    }

    /// Copia un modulo e, dentro di lui, le versioni di altri moduli che usa solo lui.
    fn place(&self, module: &Path, to: &Path, users: &mut Vec<PathBuf>) -> Result<(), Error> {
        self.copy(module, to)?;
        users.push(module.into());
        let neighbours = module
            .ancestors()
            .find(|folder| folder.file_name().is_some_and(|name| name == MODULES));
        for (name, path) in list(neighbours.ok_or("modulo fuori da node_modules")?)? {
            if path.is_symlink() {
                self.link(&path, &to.join(MODULES).join(name), users)?;
            }
        }
        users.pop();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn links_become_modules() {
        let root = std::env::temp_dir().join(format!("nova-moduli-{}", std::process::id()));
        let from = root.join("da");
        let module = |stored: &str, name: &str| {
            let folder = from.join(format!("node_modules/.pnpm/{stored}/node_modules/{name}"));
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("index.js"), stored).unwrap();
        };
        module("a@1", "a");
        module("@g+b@1", "@g/b");
        module("@g+b@2", "@g/b");
        let link = |target: &str, link: &str| {
            let link = from.join(link);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            symlink(target, link).unwrap();
        };
        link(".pnpm/a@1/node_modules/a", "node_modules/a");
        // `a` usa la prima versione di `b`, che a sua volta usa `a`.
        link(
            "../../../@g+b@1/node_modules/@g/b",
            "node_modules/.pnpm/a@1/node_modules/@g/b",
        );
        link(
            "../../a@1/node_modules/a",
            "node_modules/.pnpm/@g+b@1/node_modules/a",
        );
        link(
            "../../../node_modules/.pnpm/a@1/node_modules/a",
            "extensions/una/node_modules/a",
        );
        let to = root.join("a");
        copy(&from, &to).unwrap();
        let read = |path: &str| fs::read_to_string(to.join(path)).ok();
        assert_eq!(read("node_modules/a/index.js").as_deref(), Some("a@1"));
        assert_eq!(
            read("node_modules/@g/b/index.js").as_deref(),
            Some("@g+b@2")
        );
        assert_eq!(
            read("node_modules/a/node_modules/@g/b/index.js").as_deref(),
            Some("@g+b@1")
        );
        assert!(!to.join("extensions/una/node_modules/a").exists());
        assert!(!to.join("node_modules/.pnpm").exists());
        fs::remove_dir_all(root).unwrap();
    }
}

//! Cestino: ciò che si elimina resta sul disco finché l'utente non decide di svuotarlo.
//!
//! Ogni elemento ha una cartella numerata con due cose: [`ORIGIN`], che dice da dove viene, ed [`ITEM`], l'elemento
//! stesso. La prima si scrive e si salva prima di spostare il secondo, così in ogni momento un elemento si trova o al
//! suo posto o nel cestino, sempre con la sua provenienza.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::transfer::{free_name, remove, save_folder};

/// Nome della cartella del cestino, nascosta tra quelle dell'utente.
pub(crate) const FOLDER: &str = ".cestino";
const ORIGIN: &str = "origine";
const ITEM: &str = "elemento";
/// Fine del nome di un elemento che si sta eliminando per sempre: non si può più ripristinare.
const DOOMED: &str = "-eliminato";

/// Elemento nel cestino.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trashed {
    number: u64,
    /// Posto di prima, rispetto alla cartella dell'utente.
    pub origin: PathBuf,
    /// Quando è stato eliminato, in secondi dal 1970.
    pub time: u64,
    pub is_folder: bool,
}

impl Trashed {
    /// Nome che aveva.
    #[must_use]
    pub fn name(&self) -> String {
        let name = self.origin.file_name().unwrap_or(OsStr::new("?"));
        name.to_string_lossy().into_owned()
    }
}

/// Cestino di una cartella dell'utente.
#[derive(Clone, Debug)]
pub struct Trash {
    root: PathBuf,
}

impl Trash {
    /// `root` è la cartella dell'utente: gli elementi restano sullo stesso disco, quindi si spostano senza copiarli.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn folder(&self) -> PathBuf {
        self.root.join(FOLDER)
    }

    fn slot(&self, number: u64) -> PathBuf {
        self.folder().join(number.to_string())
    }

    /// Dove si trova un elemento finché è nel cestino.
    #[must_use]
    pub fn path(&self, item: &Trashed) -> PathBuf {
        self.slot(item.number).join(ITEM)
    }

    /// Può contenere questo elemento: sta nella cartella dell'utente e non è già nel cestino.
    #[must_use]
    pub fn accepts(&self, path: &Path) -> bool {
        path != self.root && path.starts_with(&self.root) && !path.starts_with(self.folder())
    }

    pub fn put(&self, path: &Path) -> io::Result<Trashed> {
        let origin = path.strip_prefix(&self.root).ok();
        let origin = origin.filter(|_| self.accepts(path));
        let origin = origin.ok_or(ErrorKind::InvalidInput)?;
        let text = origin.to_str().filter(|text| !text.contains('\n'));
        let text = text.ok_or(ErrorKind::InvalidFilename)?;
        let is_folder = fs::symlink_metadata(path)?.is_dir();
        fs::create_dir_all(self.folder())?;
        let (number, slot) = self.create_slot()?;
        let time = SystemTime::now().duration_since(UNIX_EPOCH);
        let time = time.map_or(0, |time| time.as_secs());
        let moved =
            write_origin(&slot, text, time).and_then(|()| fs::rename(path, slot.join(ITEM)));
        if let Err(error) = moved {
            let _ = fs::remove_dir_all(&slot);
            return Err(error);
        }
        save_folder(&slot)?;
        Ok(Trashed {
            number,
            origin: origin.into(),
            time,
            is_folder,
        })
    }

    /// Occupa il numero dopo l'ultimo.
    fn create_slot(&self) -> io::Result<(u64, PathBuf)> {
        let mut last = 0;
        for entry in fs::read_dir(self.folder())? {
            last = last.max(number(&entry?.file_name()).unwrap_or(0));
        }
        let slot = self.slot(last + 1);
        fs::create_dir(&slot)?;
        Ok((last + 1, slot))
    }

    /// Dal più recente. Ciò che non si riesce a leggere si tralascia, ma resta sul disco.
    pub fn list(&self) -> io::Result<Vec<Trashed>> {
        let entries = match fs::read_dir(self.folder()) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut list = Vec::new();
        for entry in entries {
            let name = entry?.file_name();
            list.extend(number(&name).and_then(|number| self.read(number)));
        }
        list.sort_by_key(|item: &Trashed| std::cmp::Reverse(item.number));
        Ok(list)
    }

    fn read(&self, number: u64) -> Option<Trashed> {
        let slot = self.slot(number);
        let text = fs::read_to_string(slot.join(ORIGIN)).ok()?;
        let (time, origin) = text.strip_suffix('\n')?.split_once('\n')?;
        let origin = PathBuf::from(origin);
        // Il file può essere stato alterato: non deve far uscire dalla cartella dell'utente.
        let is_inside = origin
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
        let item = fs::symlink_metadata(slot.join(ITEM)).ok()?;
        (is_inside && origin.file_name().is_some()).then_some(Trashed {
            number,
            time: time.parse().ok()?,
            origin,
            is_folder: item.is_dir(),
        })
    }

    /// Rimette un elemento dov'era, con un altro nome se il suo è occupato, e restituisce il posto.
    pub fn restore(&self, item: &Trashed) -> io::Result<PathBuf> {
        let origin = self.root.join(&item.origin);
        let folder = origin.parent().unwrap_or(&self.root);
        // Per la cartella principale di un disco la richiesta di crearla non è valida, anche se esiste.
        if !folder.is_dir() {
            fs::create_dir_all(folder)?;
        }
        let target = free_name(folder, origin.file_name().unwrap_or_default());
        let slot = self.slot(item.number);
        fs::rename(slot.join(ITEM), &target)?;
        save_folder(folder)?;
        // L'elemento è già al suo posto: se questo non riesce ci pensa `clean`.
        let _ = fs::remove_dir_all(slot);
        Ok(target)
    }

    /// Elimina per sempre.
    pub fn destroy(&self, item: &Trashed) -> io::Result<()> {
        let slot = self.slot(item.number);
        // Prima cambia nome: interrotta a metà, l'eliminazione non lascia una cartella incompleta che sembra intera.
        let doomed = self.folder().join(format!("{}{DOOMED}", item.number));
        fs::rename(slot, &doomed)?;
        save_folder(&self.folder())?;
        remove(&doomed)
    }

    /// Completa ciò che uno spegnimento ha interrotto.
    pub fn clean(&self) -> io::Result<()> {
        let entries = match fs::read_dir(self.folder()) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let is_doomed = name.to_string_lossy().ends_with(DOOMED);
            // Senza l'elemento resta solo la provenienza: non era ancora arrivato, oppure è già tornato al suo posto.
            let has_item = || match fs::symlink_metadata(entry.path().join(ITEM)) {
                Err(error) => error.kind() != ErrorKind::NotFound,
                Ok(_) => true,
            };
            if is_doomed || number(&name).is_some() && !has_item() {
                remove(&entry.path())?;
            }
        }
        Ok(())
    }
}

fn number(name: &OsStr) -> Option<u64> {
    name.to_str()?.parse().ok()
}

fn write_origin(slot: &Path, origin: &str, time: u64) -> io::Result<()> {
    let mut file = File::create_new(slot.join(ORIGIN))?;
    writeln!(file, "{time}\n{origin}")?;
    file.sync_all()?;
    save_folder(slot)
}

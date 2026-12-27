//! Copie e spostamenti, un passo breve alla volta.
//!
//! Regole, valide anche se il computer si spegne tra due passi qualsiasi:
//!
//! - un originale non viene mai modificato, e si elimina solo quando la copia è completa, riletta, confrontata e
//!   permanente sul disco;
//! - una copia ha il proprio nome solo quando è completa: fino ad allora ne ha uno provvisorio e nascosto;
//! - nulla di ciò che esiste viene sostituito: se il nome è occupato la copia ne prende un altro.

use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::zip::Fault;

/// Byte copiati o confrontati in un passo.
pub(crate) const CHUNK: usize = 256 << 10;
/// Inizio dei nomi provvisori.
const PARTIAL: &str = ".rustyfiles-incompleto-";
/// Cartelle una dentro l'altra, al massimo.
const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Copy,
    Move,
}

/// Perché un lavoro si è fermato.
#[derive(Debug)]
pub enum Failure {
    /// Una cartella non può finire dentro a sé stessa.
    Inside(PathBuf),
    /// La copia riletta è diversa: l'originale è cambiato nel frattempo, o il disco ha un difetto.
    Different(PathBuf),
    /// Troppe cartelle una dentro l'altra.
    Deep(PathBuf),
    /// Non è un file né una cartella.
    Special(PathBuf),
    /// Lo spostamento è riuscito, ma l'originale è cambiato nel frattempo: ciò che è cambiato resta dov'era.
    Leftover(PathBuf),
    /// Il nome non può stare in un archivio.
    Name(PathBuf),
    /// L'archivio non contiene nulla.
    Empty(PathBuf),
    /// L'archivio non si può usare.
    Archive(PathBuf, Fault),
    File(PathBuf, io::Error),
}

/// Elemento arrivato a destinazione: posto di prima e nuovo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Elemento di una cartella da copiare.
#[derive(Debug)]
struct Entry {
    from: PathBuf,
    to: PathBuf,
    is_folder: bool,
    /// Lunghezza e data di un file quando è stato copiato.
    version: Option<(u64, SystemTime)>,
}

/// Elemento scelto dall'utente, con ciò che contiene.
#[derive(Debug)]
struct Item {
    from: PathBuf,
    /// Nome provvisorio.
    partial: PathBuf,
    /// Trovati e non ancora copiati.
    waiting: Vec<(Entry, usize)>,
    /// Copiati, nell'ordine in cui sono stati trovati: ogni cartella precede ciò che contiene.
    copied: Vec<Entry>,
}

#[derive(Debug)]
struct Pair {
    source: File,
    copy: File,
    entry: Entry,
}

#[derive(Debug)]
enum Stage {
    /// Sceglie il prossimo elemento.
    Next,
    /// Copia ciò che attende.
    Copy(Item),
    Write(Item, Pair),
    Compare(Item, Pair),
    /// Tutto è copiato e confrontato: manca il nome definitivo.
    Publish(Item),
    /// Elimina gli originali copiati, dall'ultimo.
    Remove(Item),
}

/// Copia o spostamento in corso.
#[derive(Debug)]
pub struct Transfer {
    kind: Kind,
    folder: PathBuf,
    sources: VecDeque<PathBuf>,
    stage: Stage,
    done: Vec<Done>,
    bytes: u64,
    /// Falso dopo il primo tentativo tra due dischi: da allora si copia.
    pub(crate) can_rename: bool,
    buffers: [Vec<u8>; 2],
}

pub(crate) fn at<T>(path: &Path, result: io::Result<T>) -> Result<T, Failure> {
    result.map_err(|error| Failure::File(path.into(), error))
}

/// Rende permanenti le modifiche a una cartella: senza, un nuovo nome può perdersi se il computer si spegne.
pub(crate) fn save_folder(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

/// Esiste, o non si può sapere: in entrambi i casi il nome non è libero.
fn is_taken(path: &Path) -> bool {
    !matches!(fs::symlink_metadata(path), Err(error) if error.kind() == ErrorKind::NotFound)
}

/// Un nome libero nella cartella, il più simile a quello chiesto: `foto.jpg`, `foto (2).jpg`, e così via.
#[must_use]
pub fn free_name(folder: &Path, name: &OsStr) -> PathBuf {
    let mut paths = names(name).map(|name| folder.join(name));
    let path = paths.find(|path| !is_taken(path));
    path.unwrap_or_else(|| unreachable!("i nomi non finiscono"))
}

/// Il nome chiesto e quelli con un numero, in ordine e senza fine.
pub(crate) fn names(name: &OsStr) -> impl Iterator<Item = OsString> {
    let path = Path::new(name);
    let stem = path.file_stem().unwrap_or(name).to_string_lossy();
    let extension = path.extension().map(OsStr::to_string_lossy);
    let others = (2_u32..).map(move |number| match &extension {
        Some(extension) => format!("{stem} ({number}).{extension}").into(),
        None => format!("{stem} ({number})").into(),
    });
    std::iter::once(name.to_owned()).chain(others)
}

/// Un nome provvisorio libero.
pub(crate) fn partial_name(folder: &Path) -> PathBuf {
    let numbers = 0_u32..;
    let mut names = numbers.map(|number| folder.join(format!("{PARTIAL}{number}")));
    let partial = names.find(|path| !is_taken(path));
    partial.unwrap_or_else(|| unreachable!("i nomi non finiscono"))
}

/// Il nome di una copia non ancora completa.
#[must_use]
pub fn is_partial(name: &OsStr) -> bool {
    name.to_string_lossy().starts_with(PARTIAL)
}

/// Elimina le copie rimaste incomplete in una cartella, per esempio dopo uno spegnimento. Va chiamata quando
/// nessun lavoro è in corso.
pub fn clean(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if is_partial(&entry.file_name()) {
            remove(&entry.path())?;
        }
    }
    Ok(())
}

/// Elimina un file, o una cartella con ciò che contiene. Un collegamento si elimina senza seguirlo.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

impl Transfer {
    #[must_use]
    pub fn new(kind: Kind, sources: Vec<PathBuf>, folder: PathBuf) -> Self {
        Self {
            kind,
            folder,
            sources: sources.into(),
            stage: Stage::Next,
            done: Vec::new(),
            bytes: 0,
            can_rename: true,
            buffers: [vec![0; CHUNK], vec![0; CHUNK]],
        }
    }

    #[must_use]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Elementi arrivati a destinazione, anche se poi il lavoro si è fermato.
    #[must_use]
    pub fn done(&self) -> &[Done] {
        &self.done
    }

    /// Byte copiati finora.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Esegue un passo. Falso quando il lavoro è finito. Dopo un errore resta da chiamare [`Self::cancel`].
    pub fn step(&mut self) -> Result<bool, Failure> {
        match std::mem::replace(&mut self.stage, Stage::Next) {
            Stage::Next => return self.next(),
            Stage::Copy(item) => self.copy(item),
            Stage::Write(item, pair) => self.write(item, pair),
            Stage::Compare(item, pair) => self.compare(item, pair),
            Stage::Publish(item) => self.publish(item),
            Stage::Remove(item) => self.remove(item),
        }?;
        Ok(true)
    }

    /// Rinuncia a ciò che non è ancora arrivato. L'originale non è stato toccato, a meno che la sua copia non fosse già
    /// completa.
    pub fn cancel(&mut self) -> io::Result<()> {
        self.sources.clear();
        self.stage = Stage::Next;
        clean(&self.folder)
    }

    fn next(&mut self) -> Result<bool, Failure> {
        let Some(from) = self.sources.pop_front() else {
            return Ok(false);
        };
        if self.folder.starts_with(&from) {
            return Err(Failure::Inside(from));
        }
        let name = from.file_name().unwrap_or_default();
        if self.kind == Kind::Move {
            if from.parent() == Some(&self.folder) {
                // È già lì.
                return Ok(true);
            }
            let to = free_name(&self.folder, name);
            let renamed = if self.can_rename {
                fs::rename(&from, &to)
            } else {
                Err(ErrorKind::CrossesDevices.into())
            };
            match renamed {
                Ok(()) => {
                    at(&self.folder, save_folder(&self.folder))?;
                    self.done.push(Done { from, to });
                    return Ok(true);
                }
                Err(error) if error.kind() == ErrorKind::CrossesDevices => {
                    self.can_rename = false;
                }
                Err(error) => return Err(Failure::File(from, error)),
            }
        }
        let partial = partial_name(&self.folder);
        let is_folder = at(&from, fs::symlink_metadata(&from))?.is_dir();
        let entry = Entry {
            from: from.clone(),
            to: partial.clone(),
            is_folder,
            version: None,
        };
        self.stage = Stage::Copy(Item {
            from,
            partial,
            waiting: vec![(entry, 0)],
            copied: Vec::new(),
        });
        Ok(true)
    }

    fn copy(&mut self, mut item: Item) -> Result<(), Failure> {
        let Some((entry, depth)) = item.waiting.pop() else {
            self.stage = Stage::Publish(item);
            return Ok(());
        };
        let Entry { from, to, .. } = &entry;
        if entry.is_folder {
            if depth >= MAX_DEPTH {
                return Err(Failure::Deep(entry.from));
            }
            at(to, fs::create_dir(to))?;
            for child in at(from, fs::read_dir(from))? {
                let child = at(from, child)?;
                let kind = at(&child.path(), child.file_type())?;
                if !kind.is_dir() && !kind.is_file() {
                    return Err(Failure::Special(child.path()));
                }
                let entry = Entry {
                    from: child.path(),
                    to: to.join(child.file_name()),
                    is_folder: kind.is_dir(),
                    version: None,
                };
                item.waiting.push((entry, depth + 1));
            }
            item.copied.push(entry);
            self.stage = Stage::Copy(item);
            return Ok(());
        }
        let before = at(from, fs::symlink_metadata(from))?;
        if !before.is_file() {
            return Err(Failure::Special(entry.from));
        }
        let version = Some((before.len(), at(from, before.modified())?));
        let source = at(from, File::open(from))?;
        let copy = at(to, File::create_new(to))?;
        let entry = Entry { version, ..entry };
        self.stage = Stage::Write(
            item,
            Pair {
                source,
                copy,
                entry,
            },
        );
        Ok(())
    }

    fn write(&mut self, item: Item, mut pair: Pair) -> Result<(), Failure> {
        let Entry { from, to, .. } = &pair.entry;
        let [buffer, _] = &mut self.buffers;
        let count = at(from, pair.source.read(buffer))?;
        if count > 0 {
            at(to, pair.copy.write_all(&buffer[..count]))?;
            self.bytes += count as u64;
            self.stage = Stage::Write(item, pair);
            return Ok(());
        }
        at(to, pair.copy.sync_all())?;
        // Si rilegge dall'inizio, con file aperti di nuovo.
        pair.source = at(from, File::open(from))?;
        pair.copy = at(to, File::open(to))?;
        self.stage = Stage::Compare(item, pair);
        Ok(())
    }

    fn compare(&mut self, mut item: Item, mut pair: Pair) -> Result<(), Failure> {
        let Entry { from, to, .. } = &pair.entry;
        let [source, copy] = &mut self.buffers;
        let count = at(from, fill(&mut pair.source, source))?;
        let copied = at(to, fill(&mut pair.copy, copy))?;
        if source[..count] != copy[..copied] {
            return Err(Failure::Different(pair.entry.from));
        }
        self.stage = if count > 0 {
            Stage::Compare(item, pair)
        } else {
            item.copied.push(pair.entry);
            Stage::Copy(item)
        };
        Ok(())
    }

    fn publish(&mut self, item: Item) -> Result<(), Failure> {
        for folder in item.copied.iter().filter(|entry| entry.is_folder) {
            at(&folder.to, save_folder(&folder.to))?;
        }
        let name = item.from.file_name().unwrap_or_default();
        let to = free_name(&self.folder, name);
        at(&to, fs::rename(&item.partial, &to))?;
        at(&self.folder, save_folder(&self.folder))?;
        self.done.push(Done {
            from: item.from.clone(),
            to,
        });
        if self.kind == Kind::Move {
            self.stage = Stage::Remove(item);
        }
        Ok(())
    }

    fn remove(&mut self, mut item: Item) -> Result<(), Failure> {
        let Some(entry) = item.copied.pop() else {
            return Ok(());
        };
        if entry.is_folder {
            // Solo se è vuota: ciò che è arrivato dopo la copia non va perso.
            match fs::remove_dir(&entry.from) {
                Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => {
                    return Err(Failure::Leftover(entry.from));
                }
                result => at(&entry.from, result)?,
            }
        } else {
            let now = at(&entry.from, fs::symlink_metadata(&entry.from))?;
            let version = (now.len(), at(&entry.from, now.modified())?);
            if entry.version != Some(version) {
                return Err(Failure::Leftover(entry.from));
            }
            at(&entry.from, fs::remove_file(&entry.from))?;
        }
        self.stage = Stage::Remove(item);
        Ok(())
    }
}

/// Legge finché la memoria non è piena o il file non finisce.
fn fill(file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut length = 0;
    while length < buffer.len() {
        match file.read(&mut buffer[length..])? {
            0 => break,
            count => length += count,
        }
    }
    Ok(length)
}

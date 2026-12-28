//! Ciò che una scheda mostra: gli elementi di una cartella, quelli trovati e quelli nel Cestino.

use std::fs::{self, DirEntry, FileType, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use nova_pictures::{Limit, Loading};
use nova_ui::core::Bitmap;
use nova_ui::fold;

use crate::archive;
use crate::text;
use crate::trash::{Trash, Trashed};

/// Elementi trovati, al massimo.
const MAX_FOUND: usize = 500;
/// Byte letti per l'anteprima.
const PREVIEW: usize = 2000;
/// Righe dell'anteprima.
const LINES: usize = 24;
/// Lato più lungo dell'anteprima di un'immagine, in pixel.
pub(crate) const PICTURE: Limit = Limit::Side(512);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    pub is_folder: bool,
    /// Ciò che si vede sotto al nome, prima della data.
    pub detail: String,
    /// Ultima modifica, oppure eliminazione, in secondi dal 1970.
    pub(crate) time: Option<u64>,
    pub trashed: Option<Trashed>,
}

impl Item {
    fn new(path: PathBuf, kind: FileType, metadata: Option<Metadata>) -> Self {
        let file = metadata.as_ref().filter(|_| kind.is_file());
        let time = metadata
            .as_ref()
            .and_then(|metadata| metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok());
        Self {
            name: text::name(&path),
            path,
            is_folder: kind.is_dir(),
            detail: file.map_or_else(String::new, |file| nova_ui::size(file.len())),
            time: time.map(|time| time.as_secs()),
            trashed: None,
        }
    }

    /// Riga sotto al nome.
    #[must_use]
    pub fn line(&self, utc_quarters: i8) -> String {
        let date = self.time.map(|time| text::date(time, utc_quarters));
        match date {
            Some(date) if self.detail.is_empty() => date,
            Some(date) => format!("{}, {date}", self.detail),
            None => self.detail.clone(),
        }
    }

    pub(crate) fn is_picture(&self) -> bool {
        self.icon() == "file-image"
    }

    /// Un'immagine di un tipo che si sa mostrare, a giudicare dal nome.
    pub(crate) fn is_readable_picture(&self) -> bool {
        let name = self.name.to_lowercase();
        let is_known = [".png", ".jpg", ".jpeg"]
            .iter()
            .any(|end| name.ends_with(end));
        is_known && !self.is_folder && self.trashed.is_none()
    }

    /// Icona per il tipo di file, che dipende dal nome.
    #[must_use]
    pub fn icon(&self) -> &'static str {
        if self.is_folder {
            return "folder";
        }
        let name = self.name.to_lowercase();
        match name.rsplit_once('.').map(|(_, extension)| extension) {
            Some("txt" | "md" | "csv" | "log") => "file-text",
            Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp") => "file-image",
            Some("zip" | "tar" | "gz" | "xz" | "zst" | "7z") => "archive",
            _ => "file",
        }
    }
}

/// I nomi che iniziano con un punto sono del sistema e delle applicazioni.
fn is_hidden(entry: &DirEntry) -> bool {
    entry.file_name().to_string_lossy().starts_with('.')
}

fn sort(items: &mut [Item]) {
    items.sort_by_cached_key(|item| (!item.is_folder, fold(&item.name), item.path.clone()));
}

/// Ciò che contiene una cartella, prima le altre cartelle. I nomi nascosti non compaiono.
pub fn read(folder: &Path) -> io::Result<Vec<Item>> {
    let mut items = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if !is_hidden(&entry) {
            let kind = entry.file_type()?;
            items.push(Item::new(entry.path(), kind, entry.metadata().ok()));
        }
    }
    sort(&mut items);
    Ok(items)
}

pub(crate) fn read_trash(trash: &Trash) -> io::Result<Vec<Item>> {
    let items = trash.list()?.into_iter().map(|trashed| {
        let from = trashed
            .origin
            .parent()
            .filter(|path| !path.as_os_str().is_empty());
        let from = from.map_or("Documenti".into(), text::name);
        Item {
            path: trash.path(&trashed),
            name: trashed.name(),
            is_folder: trashed.is_folder,
            detail: format!("Da {from}"),
            time: Some(trashed.time),
            trashed: Some(trashed),
        }
    });
    Ok(items.collect())
}

/// Ricerca per nome in una cartella e in ciò che contiene, una cartella alla volta.
#[derive(Debug)]
pub struct Finder {
    root: PathBuf,
    text: String,
    waiting: Vec<PathBuf>,
    /// Alcune cartelle non si sono potute leggere.
    pub has_gaps: bool,
}

impl Finder {
    /// Senza differenze tra maiuscole, minuscole e accenti.
    #[must_use]
    pub fn new(root: PathBuf, text: &str) -> Self {
        Self {
            waiting: vec![root.clone()],
            root,
            text: fold(text.trim()),
            has_gaps: false,
        }
    }

    #[must_use]
    pub fn matches(&self, name: &str) -> bool {
        fold(name).contains(&self.text)
    }

    #[must_use]
    pub fn is_done(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Non c'è altro da cercare.
    pub fn finish(&mut self) {
        self.waiting.clear();
    }

    /// Cerca nella prossima cartella.
    pub fn step(&mut self, found: &mut Vec<Item>) {
        let Some(folder) = self.waiting.pop() else {
            return;
        };
        let Ok(entries) = fs::read_dir(&folder) else {
            self.has_gaps = true;
            return;
        };
        for entry in entries {
            let entry = entry.and_then(|entry| Ok((entry.file_type()?, entry)));
            let Ok((kind, entry)) = entry else {
                self.has_gaps = true;
                break;
            };
            if is_hidden(&entry) {
                continue;
            }
            let path = entry.path();
            if self.matches(&text::name(&path)) {
                let mut item = Item::new(path.clone(), kind, None);
                let place = folder.strip_prefix(&self.root).unwrap_or(&folder);
                if !place.as_os_str().is_empty() {
                    item.detail = format!("In {}", place.display());
                }
                found.push(item);
            }
            if kind.is_dir() {
                self.waiting.push(path);
            }
        }
        if found.len() >= MAX_FOUND {
            found.truncate(MAX_FOUND);
            self.waiting.clear();
            self.has_gaps = true;
        }
        sort(found);
    }
}

/// Ciò che si vede di un file senza aprirlo.
pub(crate) enum Preview {
    Text(String),
    Picture(Bitmap),
    /// Immagine che si sta leggendo.
    Loading(Loading),
    /// Il motivo per cui non c'è.
    Nothing(String),
}

pub(crate) fn preview(path: &Path) -> Preview {
    if archive::is_archive(path) {
        return archive::describe(path).map_or_else(Preview::Nothing, Preview::Text);
    }
    match nova_pictures::open(path, PICTURE) {
        Some(Ok(loading)) => Preview::Loading(loading),
        Some(Err(reason)) => Preview::Nothing(reason.into()),
        None => match read_text(path) {
            Ok(text) => Preview::Text(text),
            Err(reason) => Preview::Nothing(reason.into()),
        },
    }
}

/// Inizio di un file di testo.
fn read_text(path: &Path) -> Result<String, &'static str> {
    use std::io::Read;

    let mut data = Vec::new();
    let file = fs::File::open(path).map_err(|_| "Il file non si può leggere.")?;
    let read = file.take(PREVIEW as u64).read_to_end(&mut data);
    read.map_err(|_| "Il file non si può leggere.")?;
    if data.is_empty() {
        return Err("Il file è vuoto.");
    }
    const NO_PREVIEW: &str = "Nessuna anteprima per questo tipo di file.";
    let text = match std::str::from_utf8(&data) {
        Ok(text) => text,
        // L'ultimo carattere può essere stato interrotto dalla lettura.
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&data[..error.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => return Err(NO_PREVIEW),
    };
    let is_text = |letter: char| !letter.is_control() || matches!(letter, '\n' | '\r' | '\t');
    if !text.chars().all(is_text) {
        return Err(NO_PREVIEW);
    }
    let lines: Vec<_> = text.lines().take(LINES).collect();
    Ok(lines.join("\n").replace('\t', "    "))
}

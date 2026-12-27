//! Applicazioni che l'utente può aprire.

use std::fs;
use std::path::Path;

use nova_app_manifest::{FILE, MAX_LENGTH, Manifest, Platform};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// Identificativo, con cui si avvia.
    pub name: String,
    /// Nome per l'utente.
    pub title: String,
    /// Una frase, o niente.
    pub description: String,
}

/// Applicazioni con finestre in una cartella, in ordine di nome. Quelle illeggibili si tralasciano: il gestore delle
/// applicazioni, che ne controlla anche la firma, non le avvierebbe.
#[must_use]
pub fn read_installed(folder: &Path) -> Vec<Installed> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<Installed> = entries
        .flatten()
        .filter_map(|entry| read(&entry.path()))
        .collect();
    found.sort_by_cached_key(|installed| (installed.title.to_lowercase(), installed.name.clone()));
    found
}

fn read(folder: &Path) -> Option<Installed> {
    let file = folder.join(FILE);
    if fs::metadata(&file).ok()?.len() > MAX_LENGTH as u64 {
        return None;
    }
    let manifest = Manifest::parse(&fs::read_to_string(file).ok()?).ok()?;
    // I programmi per Linux non hanno finestre.
    let is_shown = manifest.platform == Platform::Nova && folder.file_name()? == &*manifest.name;
    is_shown.then_some(Installed {
        name: manifest.name,
        title: manifest.title,
        description: manifest.description,
    })
}

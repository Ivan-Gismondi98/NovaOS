//! Applicazioni che l'utente può aprire.

use std::fs;
use std::path::Path;

use nova_app_manifest::{FILE, MAX_LENGTH, Manifest};
use nova_permissions::Resource;

/// Impostazioni: il menu dell'utente e la tastiera le aprono per nome.
pub(crate) const SETTINGS: &str = "impostazioni";
/// La ricerca vi apre cartelle e documenti.
pub(crate) const FILES: &str = "rustyfiles";
/// La ricerca vi apre le immagini.
pub(crate) const PHOTOS: &str = "rustyphotos";
/// Mostra quanta memoria usa ogni applicazione.
pub(crate) const MONITOR: &str = "rustymonitor";
/// Immagini dello schermo: si apre con un tasto.
pub(crate) const SHOT: &str = "rustyshot";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// Identificativo, con cui si avvia.
    pub name: String,
    /// Nome per l'utente.
    pub title: String,
    /// Una frase, o niente.
    pub description: String,
    /// Icona propria, che hanno solo le applicazioni di NOVA OS.
    pub icon: Option<&'static str>,
    /// Permessi che dichiara, con il motivo.
    pub permissions: Vec<(Resource, String)>,
}

/// NOVA Browser, che si installa a parte.
const BROWSER: &str = "nova-browser";
/// Applicazioni del sistema e loro icone.
const ICONS: [(&str, &str); 10] = [
    (SETTINGS, "settings"),
    ("rustydisks", "disks"),
    (FILES, "files"),
    (MONITOR, "system-monitor"),
    (PHOTOS, "photos"),
    ("rustysecurity", "security"),
    (SHOT, "screenshot"),
    ("rustystore", "store"),
    ("rustyterminal", "terminal"),
    ("rustyvault", "vault"),
];

/// Il Cestino di RustyFiles, in una cartella dell'utente, contiene qualcosa. Ogni elemento sta in una cartella con un
/// numero; le altre sono già eliminate per sempre.
#[must_use]
pub fn has_trash(documents: &Path) -> bool {
    let entries = fs::read_dir(documents.join(".cestino"));
    entries.into_iter().flatten().flatten().any(|entry| {
        let name = entry.file_name();
        name.to_str()
            .is_some_and(|name| name.parse::<u64>().is_ok())
    })
}

/// Applicazioni con finestre, del sistema e installate, in ordine di nome. Quelle illeggibili si tralasciano: il
/// gestore delle applicazioni, che ne controlla anche la firma, non le avvierebbe. Come fa lui, a parità di
/// identificativo conta l'applicazione del sistema.
#[must_use]
pub fn read_installed(system: &Path, folder: &Path) -> Vec<Installed> {
    let mut found = read_folder(system);
    for installed in &mut found {
        let known = ICONS.iter().find(|(name, _)| *name == installed.name);
        installed.icon = known.map(|(_, icon)| *icon);
    }
    let mut others = read_folder(folder);
    if let Some(browser) = others.iter_mut().find(|other| other.name == BROWSER) {
        browser.icon = Some("browser");
    }
    others.retain(|other| found.iter().all(|system| system.name != other.name));
    found.append(&mut others);
    found.sort_by_cached_key(|installed| (installed.title.to_lowercase(), installed.name.clone()));
    found
}

fn read_folder(folder: &Path) -> Vec<Installed> {
    let entries = fs::read_dir(folder).into_iter().flatten();
    entries
        .flatten()
        .filter_map(|entry| read(&entry.path()))
        .collect()
}

fn read(folder: &Path) -> Option<Installed> {
    let file = folder.join(FILE);
    if fs::metadata(&file).ok()?.len() > MAX_LENGTH as u64 {
        return None;
    }
    let manifest = Manifest::parse(&fs::read_to_string(file).ok()?).ok()?;
    let is_shown = manifest.has_window() && folder.file_name()? == &*manifest.name;
    is_shown.then_some(Installed {
        name: manifest.name,
        title: manifest.title,
        description: manifest.description,
        icon: None,
        permissions: manifest
            .permissions
            .into_iter()
            .map(|permission| (permission.resource, permission.reason))
            .collect(),
    })
}

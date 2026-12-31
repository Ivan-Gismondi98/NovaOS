//! Applicazioni che l'utente può aprire.

use std::path::Path;
use std::{fs, io};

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
const ICONS: [(&str, &str); 11] = [
    ("nova-assistant", "assistant"),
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

/// Applicazioni con finestre che l'utente può aprire.
///
/// Un disco può non rispondere per un momento: ciò che non si riesce a leggere resta com'era all'ultima lettura riuscita,
/// altrimenti dock ed elenco si svuoterebbero.
#[derive(Debug, Default)]
pub struct Shelves {
    system: Vec<Installed>,
    others: Vec<Installed>,
}

impl Shelves {
    /// Legge di nuovo le due cartelle. L'errore è il primo incontrato: ciò che riguarda è rimasto com'era.
    pub fn read(&mut self, system: &Path, folder: &Path) -> io::Result<()> {
        let first = read_folder(system, &mut self.system);
        for installed in &mut self.system {
            let known = ICONS.iter().find(|(name, _)| *name == installed.name);
            installed.icon = known.map(|(_, icon)| *icon);
        }
        let second = read_folder(folder, &mut self.others);
        if let Some(browser) = self.others.iter_mut().find(|other| other.name == BROWSER) {
            browser.icon = Some("browser");
        }
        first.and(second)
    }

    /// Tutte, in ordine di nome. Come fa il gestore delle applicazioni, a parità di identificativo conta quella del sistema.
    #[must_use]
    pub fn all(&self) -> Vec<Installed> {
        let mut found = self.system.clone();
        let is_new = |other: &&Installed| self.system.iter().all(|it| it.name != other.name);
        found.extend(self.others.iter().filter(is_new).cloned());
        found.sort_by_cached_key(|installed| {
            (installed.title.to_lowercase(), installed.name.clone())
        });
        found
    }
}

fn read_folder(folder: &Path, known: &mut Vec<Installed>) -> io::Result<()> {
    let entries = match fs::read_dir(folder) {
        // Nessuno ha ancora installato nulla.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            known.clear();
            return Ok(());
        }
        entries => entries?.collect::<io::Result<Vec<_>>>()?,
    };
    let mut result = Ok(());
    let mut found = Vec::new();
    for entry in entries {
        match read(&entry.path()) {
            Ok(installed) => found.extend(installed),
            Err(error) => {
                let name = entry.file_name();
                let before = known.iter().find(|it| name == *it.name);
                found.extend(before.cloned());
                result = result.and(Err(error));
            }
        }
    }
    *known = found;
    result
}

/// `None` se non è un'applicazione da mostrare. Il gestore delle applicazioni, che ne controlla anche la firma, non avvierebbe
/// quelle con una descrizione errata.
fn read(folder: &Path) -> io::Result<Option<Installed>> {
    let file = folder.join(FILE);
    let text = match fs::metadata(&file) {
        Ok(data) if data.len() > MAX_LENGTH as u64 => return Ok(None),
        Ok(_) => fs::read_to_string(file),
        Err(error) => Err(error),
    };
    let text = match text {
        Err(error) if is_missing(&error) => return Ok(None),
        text => text?,
    };
    let Ok(manifest) = Manifest::parse(&text) else {
        return Ok(None);
    };
    let is_shown =
        manifest.has_window() && folder.file_name().is_some_and(|it| it == &*manifest.name);
    Ok(is_shown.then_some(Installed {
        name: manifest.name,
        title: manifest.title,
        description: manifest.description,
        icon: None,
        permissions: manifest
            .permissions
            .into_iter()
            .map(|permission| (permission.resource, permission.reason))
            .collect(),
    }))
}

/// Il file non c'è, o non è un testo: riprovare darebbe lo stesso esito.
fn is_missing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::InvalidData
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(folder: &Path, name: &str) {
        let folder = folder.join(name);
        fs::create_dir_all(&folder).unwrap();
        let text =
            format!("identificativo = {name}\nnome = {name}\nversione = 1.0.0\neditore = Prova\n");
        fs::write(folder.join(FILE), text).unwrap();
    }

    fn names(shelves: &Shelves) -> Vec<String> {
        shelves.all().into_iter().map(|it| it.name).collect()
    }

    #[test]
    fn a_failed_reading_keeps_the_known_applications() {
        let root = std::env::temp_dir().join(format!("nova-applicazioni-{}", std::process::id()));
        let (system, others) = (root.join("sistema"), root.join("altre"));
        let mut shelves = Shelves::default();
        install(&system, FILES);
        // Senza applicazioni installate dall'utente non c'è alcun errore.
        shelves.read(&system, &others).unwrap();
        assert_eq!(names(&shelves), [FILES]);
        install(&others, "appunti");
        install(&others, "ricette");
        shelves.read(&system, &others).unwrap();
        assert_eq!(names(&shelves), ["appunti", "ricette", FILES]);

        // La descrizione di una non si legge più: una cartella al suo posto dà un errore anche a chi può leggere tutto.
        let file = others.join("ricette").join(FILE);
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        // E la cartella del sistema nemmeno.
        let away = root.join("via");
        fs::rename(&system, &away).unwrap();
        fs::write(&system, "").unwrap();
        assert!(shelves.read(&system, &others).is_err());
        assert_eq!(names(&shelves), ["appunti", "ricette", FILES]);

        // Tornano leggibili, e una è stata rimossa davvero.
        fs::remove_file(&system).unwrap();
        fs::rename(&away, &system).unwrap();
        fs::remove_dir_all(others.join("ricette")).unwrap();
        shelves.read(&system, &others).unwrap();
        assert_eq!(names(&shelves), ["appunti", FILES]);
        fs::remove_dir_all(root).unwrap();
    }
}

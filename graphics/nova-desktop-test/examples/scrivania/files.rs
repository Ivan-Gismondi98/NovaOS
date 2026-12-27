//! File di una sessione finta, uguali a quelli dello scenario `rustyfiles`.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusty_files::{Disk, Disks};

use crate::comune::Outcome;

/// Li crea anche `tools/nova-dev`, `volume.rs`.
const DOCUMENTS: [(&str, &str); 5] = [
    ("Ricette/pane.txt", "Farina\nAcqua\nLievito\n"),
    ("Viaggi/Lisbona/orari.txt", "Tram 28, ogni 10 minuti\n"),
    ("Viaggi/spese.csv", "voce;euro\ntreno;42\n"),
    ("bilancio.csv", "mese;euro\ngennaio;120\n"),
    (
        "lettera.txt",
        "Gentile Anna,\n\nti scrivo per raccontarti del viaggio a Lisbona.\n\nA presto,\nMario\n",
    ),
];
const PHOTO: (&str, &[u8]) = (
    "Viaggi/Lisbona/panorama.jpg",
    include_bytes!("../../../rusty-files/tests/immagini/panorama.jpg"),
);
/// Il 20 dicembre 2026.
const DOCUMENTS_TIME: Duration = Duration::from_secs(1_797_760_800);
/// Nome della chiavetta creata da `tools/nova-dev`, `external.rs`.
pub(crate) const STICK: &str = "LE MIE FOTO";

/// Cartelle con i documenti di un utente e con il contenuto della chiavetta.
pub(crate) fn create(place: &Path, user: &str) -> Outcome<(PathBuf, PathBuf)> {
    if place.exists() {
        fs::remove_dir_all(place)?;
    }
    let documents = place.join(user);
    let texts = DOCUMENTS.map(|(path, text)| (path, text.as_bytes()));
    for (path, data) in texts.into_iter().chain([PHOTO]) {
        let path = documents.join(path);
        fs::create_dir_all(path.parent().ok_or("cartella assente")?)?;
        fs::write(path, data)?;
    }
    // Le cartelle dopo i file, che ne cambiano la data.
    let folders = ["Ricette", "Viaggi/Lisbona", "Viaggi"];
    let files = DOCUMENTS.map(|(path, _)| path);
    for path in files.into_iter().chain([PHOTO.0]).chain(folders) {
        let file = File::open(documents.join(path))?;
        file.set_modified(UNIX_EPOCH + DOCUMENTS_TIME)?;
    }
    let stick = place.join("chiavetta");
    fs::create_dir_all(stick.join("Vacanze al mare"))?;
    fs::write(
        stick.join("Relazione finale.txt"),
        "scritto da un altro sistema\n",
    )?;
    Ok((documents, stick))
}

/// La cartella della chiavetta, se è collegata.
pub(crate) struct Stick(pub(crate) Option<PathBuf>);

impl Disks for Stick {
    fn look(&mut self) -> Vec<Disk> {
        let stick = self.0.iter().map(|path| Disk {
            name: STICK.into(),
            path: path.clone(),
            is_writable: true,
        });
        stick.collect()
    }

    fn open(&mut self, _disk: &Disk) -> Result<(), String> {
        Ok(())
    }

    fn change(&mut self, _disk: &Disk) -> Result<(), String> {
        Ok(())
    }

    fn save(&mut self, disk: &Disk) -> Result<(), String> {
        // Tra due dischi veri si copia, e la copia ha la data di oggi. Qui la chiavetta è solo un'altra cartella.
        let result = fs::read_dir(&disk.path).and_then(|mut entries| {
            entries.try_for_each(|entry| File::open(entry?.path())?.set_modified(SystemTime::now()))
        });
        result.map_err(|error| error.to_string())
    }

    fn has_lost_changes(&mut self) -> bool {
        false
    }

    fn close(&mut self, _disk: &Disk) {}
}

/// La data che RustyFiles scrive accanto a ciò che si crea adesso.
pub(crate) fn today() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    rusty_files::date(now.unwrap_or_default().as_secs())
}

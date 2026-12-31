//! File di una sessione finta, uguali a quelli dello scenario `rustyfiles`.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nova_backup_control::{Item, ItemKind};
use nova_preferences::TimeZone;
use rusty_files::{Content, Disk, Disks, Label};

use crate::comune::Outcome;
use crate::disks::{Asked, Opener};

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

/// Contenuto di un documento, dal suo percorso.
pub(crate) fn read(path: &str) -> &'static str {
    let document = DOCUMENTS.iter().find(|(name, _)| *name == path);
    document.map_or("", |(_, content)| content)
}

const PHOTO: (&str, &[u8]) = (
    "Viaggi/Lisbona/panorama.jpg",
    include_bytes!("../../../nova-pictures/tests/immagini/panorama.jpg"),
);
/// Per lo scenario `scelta-file`: un suono, e un file che ha solo il nome di un suono.
const SOUNDS: [(&str, &[u8]); 2] = [
    (
        "Suoni/campanello.wav",
        include_bytes!("../../../../assets/audio/system/notifications/NOVA_Chime.wav"),
    ),
    ("Suoni/rovinato.wav", b"non un suono\n"),
];
/// Per lo scenario `impostazioni-vpn`.
pub(crate) const VPN: (&str, &[u8]) = ("Casa.conf", include_bytes!("Casa.conf"));
/// Per lo scenario `impostazioni-aggiornamenti`: la firma del primo è alterata, il secondo non è una versione. I nomi sono
/// anche in `tools/nova-dev`, `installed.rs`.
pub(crate) const ALTERED: &str = "alterata.nova";
pub(crate) const RUINED: &str = "rovinata.nova";
pub(crate) const VERSION: &str = "sistema.nova";
/// Byte del primo: l'inizio di una versione per due partizioni da 64 MiB.
pub(crate) const ALTERED_LENGTH: u64 = 28 + 2 * 64 * 32 + 64;
const RUINED_LENGTH: u64 = 17;
/// Immagini dello scenario `rustyphotos`. L'ultima modificata è la prima.
const PICTURES: [(&str, &[u8]); 3] = [
    (
        "Immagini/Fiordo.jpg",
        include_bytes!("../../../../docs/design/wallpapers/pure.jpg"),
    ),
    (
        "Immagini/Notte.jpg",
        include_bytes!("../../../../docs/design/wallpapers/cosmic.jpg"),
    ),
    (
        "Immagini/Schermo 1.png",
        include_bytes!("../../../nova-pictures/tests/immagini/colori.png"),
    ),
];
/// Il 20 dicembre 2026.
const DOCUMENTS_TIME: Duration = Duration::from_secs(1_797_760_800);
/// Nome della chiavetta creata da `tools/nova-dev`, `external.rs`.
pub(crate) const STICK: &str = "LE MIE FOTO";

/// Disco illeggibile, da 64 MiB.
pub(crate) const UNKNOWN: &str = "Disco da 67,1 MB";
/// Lo stesso, preparato: resta il volume, da 62 MiB.
const PREPARED: &str = "Disco da 65,0 MB";

/// Una cartella dei documenti come si vede in una copia, nello scenario `impostazioni-copie`.
pub(crate) fn items(folder: &str) -> Vec<Item> {
    // La crea il gestore delle applicazioni quando si aprono le Impostazioni.
    let paths = [("Profili/", 0)].into_iter();
    let paths = paths.chain(DOCUMENTS.map(|(path, text)| (path, text.len())));
    let mut items = BTreeMap::new();
    for (path, bytes) in paths.chain([(PHOTO.0, PHOTO.1.len())]) {
        let rest = match folder {
            "" => Some(path),
            _ => path
                .strip_prefix(folder)
                .and_then(|rest| rest.strip_prefix('/')),
        };
        let Some(rest) = rest else {
            continue;
        };
        let (name, kind) = match rest.split_once('/') {
            Some((name, _)) => (name, ItemKind::Folder),
            None => (
                rest,
                ItemKind::File {
                    bytes: bytes as u64,
                },
            ),
        };
        let is_file = kind != ItemKind::Folder;
        let name = String::from(name);
        items.insert((is_file, name.to_lowercase()), Item { name, kind });
    }
    items.into_values().collect()
}

/// La cartella con i documenti di un utente nello scenario `scelta-file`.
pub(crate) fn create_with_sounds(place: &Path, user: &str) -> Outcome<PathBuf> {
    create_with(place, user, &SOUNDS, &["Suoni"])
}

/// Lo stesso, nello scenario `impostazioni-vpn`.
pub(crate) fn create_with_vpn(place: &Path, user: &str) -> Outcome<PathBuf> {
    create_with(place, user, &[VPN], &[])
}

/// Quanto è grande la versione vera: lo scrive chi prepara la prova.
pub(crate) fn version_length(output: &Path) -> Outcome<u64> {
    let length = fs::read_to_string(output.with_file_name("grandezza.txt"));
    Ok(length.map_or(Ok(48 << 20), |text| text.parse())?)
}

/// Lo stesso, nello scenario `impostazioni-aggiornamenti`. Dei file conta solo la grandezza.
pub(crate) fn create_with_versions(place: &Path, user: &str, output: &Path) -> Outcome<PathBuf> {
    let length = version_length(output)?;
    let documents = create_with(place, user, &[], &[])?;
    for (name, length) in [
        (ALTERED, ALTERED_LENGTH),
        (RUINED, RUINED_LENGTH),
        (VERSION, length),
    ] {
        let file = File::create(documents.join(name))?;
        file.set_len(length)?;
        file.set_modified(UNIX_EPOCH + DOCUMENTS_TIME)?;
    }
    Ok(documents)
}

/// Applicazioni dello scenario `impostazioni-applicazioni`, che `tools/nova-dev` scrive in `scelte`, accanto a `output`.
/// La firma della prima è alterata, e così il contenuto della seconda.
pub(crate) const FORGED: &str = "alterata.nova";
pub(crate) const DAMAGED: &str = "cambiata.nova";
pub(crate) const DIARY: &str = "diario.nova";
pub(crate) const NEW_DIARY: &str = "diario-nuovo.nova";

pub(crate) fn package(output: &Path, name: &str) -> PathBuf {
    output.with_file_name("scelte").join(name)
}

/// La cartella con i documenti di un utente e quelle applicazioni.
pub(crate) fn create_with_packages(place: &Path, user: &str, output: &Path) -> Outcome<PathBuf> {
    let packages = [FORGED, DAMAGED, DIARY, NEW_DIARY].map(|name| (name, package(output, name)));
    let packages = packages
        .iter()
        .map(|(name, path)| Ok((*name, fs::read(path)?)))
        .collect::<Outcome<Vec<_>>>()?;
    let packages: Vec<_> = packages
        .iter()
        .map(|(name, data)| (*name, &**data))
        .collect();
    create_with(place, user, &packages, &[])
}

/// Copie dell'archivio di RustyVault nello scenario `rustyvault-copia`, che `tools/nova-dev` scrive in `scelte`, accanto a
/// `output`. Un byte della seconda è cambiato.
pub(crate) const GOOD_COPY: &str = "Password di RustyVault.vault";
pub(crate) const DAMAGED_COPY: &str = "Copia rovinata.vault";

/// La cartella con i documenti di un utente e quelle copie.
pub(crate) fn create_with_copies(place: &Path, user: &str, output: &Path) -> Outcome<PathBuf> {
    let (documents, _) = create(place, user)?;
    for name in [GOOD_COPY, DAMAGED_COPY] {
        let path = documents.join(name);
        fs::copy(package(output, name), &path)?;
        File::open(path)?.set_modified(UNIX_EPOCH + DOCUMENTS_TIME)?;
    }
    Ok(documents)
}

fn create_with(
    place: &Path,
    user: &str,
    files: &[(&str, &[u8])],
    folders: &[&str],
) -> Outcome<PathBuf> {
    let (documents, _) = create(place, user)?;
    for folder in folders {
        fs::create_dir_all(documents.join(folder))?;
    }
    for (path, data) in files {
        fs::write(documents.join(path), data)?;
    }
    for path in files.iter().map(|(path, _)| path).chain(folders) {
        let file = File::open(documents.join(path))?;
        file.set_modified(UNIX_EPOCH + DOCUMENTS_TIME)?;
    }
    // La crea il gestore delle applicazioni quando si aprono le Impostazioni.
    let profiles = documents.join("Profili");
    fs::create_dir(&profiles)?;
    set_today(&profiles)?;
    Ok(documents)
}

/// Come se la cartella fosse stata creata durante la prova.
pub(crate) fn set_today(folder: &Path) -> Outcome {
    const DAY: u64 = 24 * 60 * 60;
    let today = DOCUMENTS_TIME + Duration::from_secs(6 * DAY);
    File::open(folder)?.set_modified(UNIX_EPOCH + today)?;
    Ok(())
}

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

/// Come [`create`], anche con le immagini se l'utente ha chi le apre.
pub(crate) fn create_all(
    place: &Path,
    user: &str,
    has_pictures: bool,
) -> Outcome<(PathBuf, PathBuf)> {
    let (documents, stick) = create(place, user)?;
    if has_pictures {
        add_pictures(&documents)?;
    }
    Ok((documents, stick))
}

/// Aggiunge le immagini ai documenti.
fn add_pictures(documents: &Path) -> Outcome {
    let folder = documents.join("Immagini");
    fs::create_dir_all(&folder)?;
    for (index, (path, data)) in (0..).zip(PICTURES) {
        let path = documents.join(path);
        fs::write(&path, data)?;
        let time = DOCUMENTS_TIME - Duration::from_secs(60 * index);
        File::open(path)?.set_modified(UNIX_EPOCH + time)?;
    }
    File::open(folder)?.set_modified(UNIX_EPOCH + DOCUMENTS_TIME)?;
    Ok(())
}

/// Pagina chiesta dalla scrivania, che RustyFiles non ha ancora mostrato.
pub(crate) type Wanted = Rc<Cell<Option<String>>>;

/// La chiavetta e un disco illeggibile, se sono collegati.
pub(crate) struct Sticks {
    /// Cartella della chiavetta.
    stick: Option<PathBuf>,
    unknown: Option<Disk>,
    /// Nome scelto per il disco da preparare.
    label: Label,
    opener: Opener,
    page: Wanted,
}

impl Sticks {
    pub(crate) fn new(stick: Option<PathBuf>, opener: Opener, page: Wanted) -> Self {
        let unknown = stick.is_some().then(|| Disk {
            name: UNKNOWN.into(),
            path: "/dischi/sconosciuto".into(),
            is_writable: false,
            content: Content::Unknown,
        });
        Self {
            stick,
            unknown,
            label: Label::default(),
            opener,
            page,
        }
    }
}

impl Disks for Sticks {
    fn look(&mut self) -> Vec<Disk> {
        let stick = self.stick.iter().map(|path| Disk {
            name: STICK.into(),
            path: path.clone(),
            is_writable: true,
            content: Content::Files,
        });
        let disks = stick.chain(self.unknown.clone()).collect();
        if let Some(unknown) = &mut self.unknown
            && unknown.content == Content::Preparing
            && let Some(place) = self.stick.as_ref().and_then(|stick| stick.parent())
        {
            // Al prossimo sguardo è pronto.
            let path = place.join("preparato");
            let content = match fs::create_dir_all(&path) {
                Ok(()) => Content::Files,
                Err(_) => Content::Unknown,
            };
            *unknown = Disk {
                name: match self.label.as_str() {
                    "" => PREPARED.into(),
                    name => name.into(),
                },
                path,
                is_writable: true,
                content,
            };
        }
        disks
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

    fn prepare(&mut self, _disk: &Disk, label: &Label) -> Result<(), String> {
        if let Some(unknown) = &mut self.unknown {
            unknown.content = Content::Preparing;
            self.label = *label;
        }
        Ok(())
    }

    fn show_picture(&mut self, path: &str) -> Result<(), String> {
        self.opener.ask(Asked::Picture(path.into()));
        Ok(())
    }

    fn wanted_page(&mut self) -> Option<String> {
        self.page.take()
    }

    fn has_lost_changes(&mut self) -> bool {
        false
    }

    fn close(&mut self, _disk: &Disk) {}
}

/// La data che RustyFiles scrive accanto a ciò che si crea adesso.
pub(crate) fn today() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.unwrap_or_default().as_secs();
    rusty_files::date(now, nova_time_zone::utc_quarters(TimeZone::INITIAL, now))
}

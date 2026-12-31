//! Riordino di una cartella: prima l'elenco esatto degli spostamenti, poi, se l'utente conferma, solo quelli.
//!
//! Nulla si elimina e nulla si sostituisce. Se dopo l'elenco qualcosa è cambiato, il riordino si ferma lì.

use std::collections::BTreeSet;
use std::fs::{self, Metadata};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use nova_app_protocol::Order;

use crate::text;
use crate::transfer::{Done, names, save_folder};

/// Spostamenti di una volta, al massimo: di più non si leggerebbero.
const MAX_MOVES: usize = 200;
/// Byte del registro. Oltre, restano le righe più recenti.
const MAX_RECORD: usize = 64 << 10;
const RECORD: &str = ".riordini.txt";

/// Cartelle in cui finisce ogni tipo di file. Ciò che non è qui resta dov'è.
const KINDS: [(&str, &[&str]); 5] = [
    (
        "Immagini",
        &[
            "bmp", "gif", "heic", "jpeg", "jpg", "png", "svg", "tiff", "webp",
        ],
    ),
    ("Video", &["avi", "mkv", "mov", "mp4", "webm"]),
    ("Musica", &["flac", "m4a", "mp3", "ogg", "opus", "wav"]),
    ("Archivi", &["7z", "gz", "rar", "tar", "xz", "zip", "zst"]),
    (
        "Testi",
        &[
            "csv", "doc", "docx", "epub", "md", "odp", "ods", "odt", "pdf", "ppt", "pptx", "rtf",
            "txt", "xls", "xlsx",
        ],
    ),
];
const MONTHS: [&str; 12] = [
    "gennaio",
    "febbraio",
    "marzo",
    "aprile",
    "maggio",
    "giugno",
    "luglio",
    "agosto",
    "settembre",
    "ottobre",
    "novembre",
    "dicembre",
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Move {
    from: PathBuf,
    to: PathBuf,
    /// Lunghezza e data quando l'utente l'ha visto nell'elenco.
    version: (u64, SystemTime),
}

/// Ciò che succederà, e nient'altro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Si legge nella domanda e nel registro.
    pub place: String,
    folder: PathBuf,
    moves: Vec<Move>,
    /// Ce n'erano altri, oltre a quelli elencati.
    pub has_more: bool,
}

/// Che cosa è stato fatto, anche se ci si è fermati prima della fine.
#[derive(Debug, Default)]
pub struct Tidied {
    pub done: Vec<Done>,
    /// Cartelle nuove.
    pub created: Vec<PathBuf>,
    pub problem: Option<String>,
}

fn version(metadata: &Metadata) -> io::Result<(u64, SystemTime)> {
    Ok((metadata.len(), metadata.modified()?))
}

/// La cartella di un file, se ne ha una.
fn target(name: &str, modified: SystemTime, order: Order, utc_quarters: i8) -> Option<String> {
    match order {
        Order::Kind => {
            let extension = Path::new(name).extension()?.to_str()?.to_lowercase();
            let mut kinds = KINDS.iter();
            let (folder, _) = kinds.find(|(_, all)| all.contains(&extension.as_str()))?;
            Some((*folder).into())
        }
        Order::Month => {
            let seconds = modified.duration_since(SystemTime::UNIX_EPOCH).ok()?;
            let local = text::local(seconds.as_secs(), utc_quarters);
            let (year, month, _) = nova_ui::calendar(local);
            let month_name = MONTHS.get(usize::from(month as u8).checked_sub(1)?)?;
            // Il numero mantiene l'ordine dei mesi in un elenco per nome.
            Some(format!("{year}-{month:02} {month_name}"))
        }
    }
}

impl Plan {
    /// Riguarda solo i file in `folder`: le sue cartelle, i nomi nascosti e i collegamenti restano dove sono.
    pub fn new(root: &Path, folder: &Path, order: Order, utc_quarters: i8) -> io::Result<Self> {
        let mut files = Vec::new();
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let name = entry.file_name();
            // Un nome che non si può leggere non si potrebbe mostrare nell'elenco.
            let Some(name) = name.to_str().filter(|name| !name.starts_with('.')) else {
                continue;
            };
            let metadata = fs::symlink_metadata(entry.path())?;
            if !metadata.is_file() {
                continue;
            }
            let version = version(&metadata)?;
            if let Some(target) = target(name, version.1, order, utc_quarters) {
                files.push((name.to_owned(), target, version));
            }
        }
        files.sort_by(|one, other| (&one.1, &one.0).cmp(&(&other.1, &other.0)));
        let has_more = files.len() > MAX_MOVES;
        files.truncate(MAX_MOVES);
        let mut taken = BTreeSet::new();
        let mut moves = Vec::new();
        for (name, target, version) in files {
            let place = folder.join(target);
            // Un file con il nome della cartella impedirebbe di crearla.
            if fs::symlink_metadata(&place).is_ok_and(|metadata| !metadata.is_dir()) {
                continue;
            }
            let mut free = names(name.as_ref()).map(|name| place.join(name));
            let is_free = |path: &PathBuf| !taken.contains(path) && is_free(path);
            let Some(to) = free.find(is_free) else {
                continue;
            };
            taken.insert(to.clone());
            moves.push(Move {
                from: folder.join(&name),
                to,
                version,
            });
        }
        let place = match folder.strip_prefix(root).unwrap_or(folder) {
            place if place.as_os_str().is_empty() => "Documenti".into(),
            place => place.display().to_string(),
        };
        Ok(Self {
            place,
            folder: folder.into(),
            moves,
            has_more,
        })
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.moves.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
    }

    /// Ogni spostamento: il nome di adesso e il posto nuovo, a partire dalla cartella.
    pub fn lines(&self) -> impl Iterator<Item = (String, String)> {
        self.moves.iter().map(|one| {
            let to = one.to.strip_prefix(&self.folder).unwrap_or(&one.to);
            (text::name(&one.from), to.display().to_string())
        })
    }

    /// Esegue ciò che c'è nell'elenco. Prima lo scrive nel registro, in `root`: se il computer si spegne a metà, si sa che
    /// cosa si stava spostando.
    #[must_use]
    pub fn run(&self, root: &Path, when: &str) -> Tidied {
        let mut tidied = Tidied::default();
        if let Err(error) = self.record(root, when) {
            let reason = text::reason(&error);
            tidied.problem = Some(format!(
                "Il registro non si può scrivere: {reason} Nulla è cambiato."
            ));
            return tidied;
        }
        for one in &self.moves {
            match one.perform(&mut tidied.created) {
                Ok(()) => tidied.done.push(Done {
                    from: one.from.clone(),
                    to: one.to.clone(),
                }),
                Err(problem) => {
                    tidied.problem = Some(problem);
                    break;
                }
            }
        }
        tidied
    }

    fn record(&self, root: &Path, when: &str) -> io::Result<()> {
        let count = text::count(self.len());
        let mut lines = format!("{when}, {count} in «{}»\n", self.place);
        for (from, to) in self.lines() {
            lines += &format!("  {from} -> {to}\n");
        }
        let path = root.join(RECORD);
        let mut old = match fs::read_to_string(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
            result => result?,
        };
        if old.len() + lines.len() > MAX_RECORD {
            let start = old.len() - (MAX_RECORD / 2).min(old.len());
            let start = old.ceil_char_boundary(start);
            // Dall'inizio di un riordino.
            let mut ends = old[start..]
                .match_indices('\n')
                .map(|(end, _)| start + end + 1);
            let next = ends.find(|next| !old[*next..].starts_with(' '));
            let next = next.unwrap_or(old.len());
            old.drain(..next);
        }
        let new = root.join(".riordini-nuovo.txt");
        fs::write(&new, old + &lines)?;
        fs::rename(new, path)?;
        save_folder(root)
    }
}

/// L'ultimo riordino scritto nel registro, se c'è.
#[must_use]
pub fn last_record(root: &Path) -> Option<String> {
    let text = fs::read_to_string(root.join(RECORD)).ok()?;
    let mut titles = text.lines().filter(|line| !line.starts_with(' '));
    titles.next_back().map(String::from)
}

fn is_free(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(error) if error.kind() == ErrorKind::NotFound)
}

impl Move {
    fn perform(&self, created: &mut Vec<PathBuf>) -> Result<(), String> {
        let about = |error: io::Error| text::about(&self.from, &error);
        let metadata = fs::symlink_metadata(&self.from).map_err(about)?;
        if !metadata.is_file() || version(&metadata).map_err(about)? != self.version {
            return Err(format!(
                "«{}» è cambiato dopo l'elenco. Il riordino si è fermato lì.",
                text::name(&self.from)
            ));
        }
        if !is_free(&self.to) {
            return Err(text::about(&self.to, &ErrorKind::AlreadyExists.into()));
        }
        let (Some(folder), Some(old)) = (self.to.parent(), self.from.parent()) else {
            return Err(about(ErrorKind::NotFound.into()));
        };
        if is_free(folder) {
            fs::create_dir(folder).map_err(about)?;
            created.push(folder.into());
        }
        fs::rename(&self.from, &self.to).map_err(about)?;
        // Prima il posto nuovo: se il computer si spegne in mezzo, il nome c'è due volte e non nessuna.
        save_folder(folder)
            .and_then(|()| save_folder(old))
            .map_err(about)
    }
}

/// La cartella che l'utente chiama così: il suo percorso, altrimenti l'unica con quel nome. `Err` è una frase per lui.
pub(crate) fn find_folder(root: &Path, wanted: &str) -> Result<PathBuf, String> {
    /// Cartelle guardate, al massimo.
    const MAX_FOLDERS: usize = 2000;

    let fold = |text: &str| nova_ui::fold(text);
    let wanted = wanted.trim();
    if wanted.is_empty() {
        return Ok(root.into());
    }
    let is_own = |entry: &fs::DirEntry| {
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        is_folder && !entry.file_name().to_string_lossy().starts_with('.')
    };
    let mut waiting = vec![root.to_path_buf()];
    let mut found = Vec::new();
    let mut count = 0;
    while let Some(folder) = waiting.pop() {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        for entry in entries.filter(is_own) {
            let path = entry.path();
            let place = path.strip_prefix(root).unwrap_or(&path);
            if fold(&place.to_string_lossy()) == fold(wanted) {
                return Ok(path);
            }
            if fold(&entry.file_name().to_string_lossy()) == fold(wanted) {
                found.push(path.clone());
            }
            count += 1;
            waiting.push(path);
        }
        if count > MAX_FOLDERS {
            return Err(
                "Le cartelle sono troppe per cercare questa: aprila e indicane il percorso.".into(),
            );
        }
    }
    match &*found {
        [path] => Ok(path.clone()),
        [] => Err(format!("Tra i documenti non c'è una cartella «{wanted}».")),
        _ => Err(format!(
            "Più cartelle si chiamano «{wanted}». Scrivi anche quella che la contiene, per esempio «Lavoro/{wanted}»."
        )),
    }
}

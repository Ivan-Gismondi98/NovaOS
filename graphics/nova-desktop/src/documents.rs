//! Ricerca dei documenti per nome, letti al momento: sul disco non c'è un indice.

use std::fs;
use std::path::PathBuf;

use nova_ui::{file_icon, fold};

/// Documenti mostrati, al massimo.
pub(crate) const MAX_DOCUMENTS: usize = 5;
/// Byte di un percorso o di un testo: una richiesta al gestore delle applicazioni ne contiene poco di più.
const MAX_LENGTH: usize = 1000;
/// Nomi che si tengono in memoria tra una lettera e l'altra: circa 10 MB. Se sono di più si rileggono ogni volta.
const MAX_KNOWN: usize = 100_000;
/// Nomi confrontati prima di controllare se l'utente ha scritto altro.
const CHUNK: usize = 1000;

/// Documento o cartella. Il percorso parte dalla cartella dei documenti.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub path: String,
    pub is_folder: bool,
}

impl Document {
    pub(crate) fn name(&self) -> &str {
        self.path
            .rsplit_once('/')
            .map_or(&self.path, |(_, name)| name)
    }

    /// Dove si trova.
    pub(crate) fn place(&self) -> String {
        let folder = self.path.rsplit_once('/').map(|(folder, _)| folder);
        folder.map_or_else(|| "Documenti".into(), |folder| format!("In {folder}"))
    }

    pub(crate) fn icon(&self) -> &'static str {
        if self.is_folder {
            "folder"
        } else {
            file_icon(self.name())
        }
    }

    /// Un'immagine di un tipo che RustyPhotos sa mostrare, a giudicare dal nome.
    pub(crate) fn is_picture(&self) -> bool {
        let name = self.name().to_lowercase();
        let mut ends = [".png", ".jpg", ".jpeg"].iter();
        !self.is_folder && ends.any(|end| name.ends_with(end))
    }
}

/// Ciò che si è trovato per un testo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Documents {
    pub text: String,
    /// I più vicini al testo, dal migliore.
    pub first: Vec<Document>,
    /// Quanti sono in tutto.
    pub count: usize,
}

/// Vero se il nome contiene il testo, come nella ricerca di RustyFiles: «Mostra tutti» continua lì con lo stesso
/// risultato. Il testo è già senza accenti e maiuscole.
pub(crate) fn matches(name: &str, text: &str) -> bool {
    !text.is_empty() && fold(name).contains(text)
}

pub(crate) fn folded(text: &str) -> String {
    fold(text.trim())
}

/// Quanto un nome è lontano dal testo, che contiene: uguale, anche senza l'estensione, poi all'inizio, poi all'inizio
/// di una parola.
fn distance(name: &str, text: &str) -> u8 {
    let name = fold(name);
    let stem = name.rsplit_once('.').map_or(&*name, |(stem, _)| stem);
    let mut words = name.split(|letter: char| !letter.is_alphanumeric());
    if name == text || stem == text {
        0
    } else if name.starts_with(text) {
        1
    } else if words.any(|word| word.starts_with(text)) {
        2
    } else {
        3
    }
}

/// Cerca nei documenti. Tiene in memoria i nomi già letti fino a [`Self::forget`], così ogni lettera in più continua da
/// dove era arrivata la precedente.
pub struct Finder {
    root: PathBuf,
    known: Vec<Document>,
    /// Cartelle da leggere. Il percorso parte da `root`.
    waiting: Vec<PathBuf>,
}

impl Finder {
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            known: Vec::new(),
            waiting: vec![PathBuf::new()],
        }
    }

    /// La prossima ricerca legge tutto da capo.
    pub fn forget(&mut self) {
        self.known = Vec::new();
        self.waiting = vec![PathBuf::new()];
    }

    /// Cerca nella cartella e in ciò che contiene, tranne i nomi nascosti e i collegamenti. Una cartella illeggibile si
    /// tralascia. Assente se `is_wanted` dice che l'utente ha già scritto altro.
    pub fn find(&mut self, text: &str, is_wanted: &mut dyn FnMut() -> bool) -> Option<Documents> {
        let wanted = folded(text);
        let mut documents = Documents {
            text: text.into(),
            ..Documents::default()
        };
        if wanted.is_empty() || text.len() > MAX_LENGTH {
            return Some(documents);
        }
        let mut best = Vec::new();
        for known in self.known.chunks(CHUNK) {
            if !is_wanted() {
                return None;
            }
            for document in known {
                documents.count += usize::from(consider(document, &wanted, &mut best));
            }
        }
        while let Some(folder) = self.waiting.pop() {
            if !is_wanted() {
                self.waiting.push(folder);
                return None;
            }
            let Ok(entries) = fs::read_dir(self.root.join(&folder)) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let name = entry.file_name();
                let Some(name) = name.to_str().filter(|name| !name.starts_with('.')) else {
                    continue;
                };
                let path = folder.join(name);
                if (kind.is_file() || kind.is_dir())
                    && let Some(path) = path.to_str()
                {
                    let document = Document {
                        path: path.into(),
                        is_folder: kind.is_dir(),
                    };
                    documents.count += usize::from(consider(&document, &wanted, &mut best));
                    self.known.push(document);
                }
                if kind.is_dir() {
                    self.waiting.push(path);
                }
            }
        }
        if self.known.len() > MAX_KNOWN {
            self.forget();
        }
        documents.first = best.into_iter().map(|(_, document)| document).collect();
        Some(documents)
    }
}

type Ranked = ((u8, usize, String), Document);

/// Vero se il documento contiene il testo. In `best` restano solo i migliori, in ordine.
fn consider(document: &Document, wanted: &str, best: &mut Vec<Ranked>) -> bool {
    let name = document.name();
    if !matches(name, wanted) {
        return false;
    }
    if document.path.len() <= MAX_LENGTH {
        let depth = document.path.matches('/').count();
        let new = (
            (distance(name, wanted), depth, fold(name)),
            document.clone(),
        );
        let key = |(order, document): &Ranked| (order.clone(), document.path.clone());
        let position = best.partition_point(|old| key(old) < key(&new));
        if position < MAX_DOCUMENTS {
            best.insert(position, new);
            best.truncate(MAX_DOCUMENTS);
        }
    }
    true
}

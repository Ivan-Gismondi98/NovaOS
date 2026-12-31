//! Elenco dei file di un pacchetto.

use alloc::string::String;
use alloc::vec::Vec;

use nova_app_manifest::Kind;

/// File di un pacchetto.
pub const MAX_FILES: usize = 16_384;
/// Byte di tutti i contenuti: 16 GiB.
const MAX_CONTENT: u64 = 16 << 30;
/// Caratteri di un pacchetto di [`nova_app_manifest::Kind::Fonts`], in un solo file OpenType.
pub const FONT: &str = "caratteri.ttf";
/// La loro licenza. Il pacchetto non contiene altro.
pub const FONT_LICENSE: &str = "licenza.txt";
/// Pesi di un pacchetto di [`nova_app_manifest::Kind::Model`], in formato GGUF.
pub const MODEL: &str = "modello.gguf";
/// Le parole che il modello conosce, nel formato di Hugging Face.
pub const VOCABULARY: &str = "vocabolario.json";
/// La licenza del modello. Il pacchetto non contiene altro.
pub const MODEL_LICENSE: &str = "licenza.txt";
/// Byte del vocabolario: chi lo usa lo tiene in memoria.
pub const MAX_VOCABULARY: u64 = 64 << 20;
/// Byte di un file di caratteri: restano tutti in memoria.
pub const MAX_FONT: u64 = 32 << 20;
/// Byte di un percorso e di ogni suo nome.
const MAX_PATH: usize = 1024;
const MAX_NAME: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Relativo alla cartella dell'applicazione, con `/` tra i nomi.
    pub path: String,
    pub length: u64,
    /// SHA-256 del contenuto.
    pub fingerprint: [u8; 32],
}

/// Un percorso resta dentro la cartella dell'applicazione e non prende il posto dei file che vi aggiunge
/// l'installazione.
#[must_use]
pub fn is_valid_path(path: &str) -> bool {
    let is_valid_name = |name: &str| {
        (1..=MAX_NAME).contains(&name.len())
            && !matches!(name, "." | "..")
            && !name
                .chars()
                .any(|character| character.is_control() || character == '\\')
    };
    path.len() <= MAX_PATH
        && path.split('/').all(is_valid_name)
        && !path.split('/').next().is_some_and(|first| {
            [nova_app_manifest::FILE, nova_app_manifest::SEAL].contains(&first)
        })
}

/// Un pacchetto di caratteri contiene solo quelli e la licenza: niente che si possa eseguire.
fn are_fonts(files: &[File]) -> bool {
    let paths = files.iter().map(|file| &*file.path);
    paths.eq([FONT, FONT_LICENSE]) && (1..=MAX_FONT).contains(&files[0].length)
}

/// Come [`are_fonts`], per un modello.
fn are_model(files: &[File]) -> bool {
    let paths = files.iter().map(|file| &*file.path);
    paths.eq([MODEL_LICENSE, MODEL, VOCABULARY])
        && files[1].length > 0
        && (1..=MAX_VOCABULARY).contains(&files[2].length)
}

/// Vero se un pacchetto di questo tipo può contenere questi file.
pub(crate) fn fit(kind: Kind, files: &[File]) -> bool {
    match kind {
        Kind::Application | Kind::Service => true,
        Kind::Fonts => are_fonts(files),
        Kind::Model => are_model(files),
    }
}

/// Percorsi ammessi, in ordine e senza ripetizioni. Nessun file è anche una cartella.
fn are_valid(files: &[File]) -> bool {
    let is_file = |path: &str| {
        let search = files.binary_search_by(|file| file.path.as_str().cmp(path));
        search.is_ok()
    };
    let total = files
        .iter()
        .try_fold(0_u64, |total, file| total.checked_add(file.length));
    files.len() <= MAX_FILES
        && total.is_some_and(|total| total <= MAX_CONTENT)
        && files.is_sorted_by(|one, other| one.path < other.path)
        && files.iter().all(|file| {
            let mut parents = file.path.match_indices('/').map(|(at, _)| &file.path[..at]);
            is_valid_path(&file.path) && !parents.any(is_file)
        })
}

/// Per ogni file: 2 byte per la lunghezza del percorso, 8 per quella del contenuto, l'impronta e il
/// percorso.
pub(crate) fn encode(files: &[File]) -> Option<Vec<u8>> {
    if !are_valid(files) {
        return None;
    }
    let mut list = Vec::new();
    for file in files {
        list.extend((file.path.len() as u16).to_le_bytes());
        list.extend(file.length.to_le_bytes());
        list.extend(file.fingerprint);
        list.extend(file.path.as_bytes());
    }
    Some(list)
}

pub(crate) fn decode(mut list: &[u8]) -> Option<Vec<File>> {
    let mut files = Vec::new();
    while !list.is_empty() {
        let (path_length, rest) = list.split_first_chunk()?;
        let (length, rest) = rest.split_first_chunk()?;
        let (fingerprint, rest) = rest.split_first_chunk()?;
        let (path, rest) = rest.split_at_checked(u16::from_le_bytes(*path_length).into())?;
        files.push(File {
            path: str::from_utf8(path).ok()?.into(),
            length: u64::from_le_bytes(*length),
            fingerprint: *fingerprint,
        });
        list = rest;
    }
    are_valid(&files).then_some(files)
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    fn file(path: &str, length: u64) -> File {
        File {
            path: path.into(),
            length,
            fingerprint: [7; 32],
        }
    }

    #[test]
    fn a_path_stays_in_its_folder() {
        for path in ["programma", "immagini/logo 1.png", "a/b/c", "...", "è"] {
            assert!(is_valid_path(path), "{path}");
        }
        let long = "a".repeat(MAX_NAME + 1);
        for path in [
            "",
            "/",
            "/a",
            "a/",
            "a//b",
            ".",
            "..",
            "../a",
            "a/../b",
            "a\\b",
            "a\nb",
            "a\0",
            "applicazione.txt",
            "applicazione.firma",
            "applicazione.txt/a",
            &long,
        ] {
            assert!(!is_valid_path(path), "{path}");
        }
        assert!(!is_valid_path(&"a/".repeat(MAX_PATH)));
    }

    #[test]
    fn a_list_has_one_form() {
        let good = [file("a", 1), file("a-b", 0), file("b/c", 5), file("b/d", 5)];
        assert_eq!(decode(&encode(&good).unwrap()).unwrap(), good);
        assert_eq!(decode(&[]), Some(Vec::new()));
        for bad in [
            &[file("b", 1), file("a", 1)][..],
            &[file("a", 1), file("a", 1)],
            &[file("a", 1), file("a-b", 1), file("a/c", 1)],
            &[file("a", MAX_CONTENT), file("b", 1)],
            &[file("a", u64::MAX), file("b", 1)],
            &[file("../a", 1)],
        ] {
            assert_eq!(encode(bad), None);
        }
        let many: Vec<_> = (0..=MAX_FILES)
            .map(|index| file(&format!("{index:05}"), 0))
            .collect();
        assert!(encode(&many[1..]).is_some());
        assert_eq!(encode(&many), None);
    }
}

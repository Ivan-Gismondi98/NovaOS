//! Quale documento nomina una domanda, e che cosa se ne può leggere.

use std::fmt::Write;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Byte letti da un documento.
const MAX_TEXT: u64 = 1400;
/// Documenti esaminati e nominati, al massimo.
const MAX_FILES: usize = 2000;
const MAX_NAMES: usize = 20;
const MAX_DEPTH: usize = 8;

/// Percorsi dei documenti, da quelli più in alto. Esclude i nomi nascosti e i collegamenti, che potrebbero portare altrove.
#[must_use]
pub fn list(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut folders = vec![root.to_owned()];
    for _ in 0..MAX_DEPTH {
        let mut deeper = Vec::new();
        for folder in folders {
            let Ok(entries) = fs::read_dir(folder) else {
                continue;
            };
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(fs::DirEntry::file_name);
            for entry in entries {
                let name = entry.file_name();
                let is_hidden = name.to_str().is_none_or(|name| name.starts_with('.'));
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if is_hidden {
                    continue;
                } else if kind.is_dir() {
                    deeper.push(entry.path());
                } else if kind.is_file() {
                    files.push(entry.path());
                }
                if files.len() >= MAX_FILES {
                    return files;
                }
            }
        }
        folders = deeper;
    }
    files
}

/// Il documento di cui la domanda contiene tutte le parole del nome. Tra più d'uno, quello con il nome più lungo.
#[must_use]
pub fn named<'a>(files: &'a [PathBuf], question: &str) -> Option<&'a Path> {
    let asked = words(question);
    let matches = files.iter().filter_map(|file| {
        let name = words(file.file_stem()?.to_str()?);
        let is_named = !name.is_empty() && name.iter().all(|word| asked.contains(word));
        let length: usize = name.iter().map(String::len).sum();
        is_named.then_some((length, file))
    });
    // A pari lunghezza vince il primo, cioè quello più in alto.
    let best = matches.reduce(|best, other| if other.0 > best.0 { other } else { best })?;
    Some(best.1)
}

fn words(text: &str) -> Vec<String> {
    let words = text.split(|letter: char| !letter.is_alphanumeric());
    words
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Ciò che si può dire di un documento: il nome per l'utente e il testo.
#[must_use]
pub fn describe(root: &Path, question: &str) -> (Option<String>, String) {
    let files = list(root);
    let show = |file: &Path| {
        file.strip_prefix(root)
            .unwrap_or(file)
            .display()
            .to_string()
    };
    if let Some(file) = named(&files, question) {
        let name = show(file);
        let text = match read(file) {
            Some((text, true)) => format!("Testo di {name}:\n{text}\n"),
            Some((text, false)) => format!("Inizio di {name}, che è più lungo:\n{text}\n"),
            None => format!("{name} non è un documento di solo testo: non si può leggere.\n"),
        };
        return (Some(name), text);
    }
    let mut text = match files.len() {
        0 => return (None, "Non ci sono documenti.\n".into()),
        MAX_FILES => format!("Almeno {MAX_FILES} documenti, tra cui:\n"),
        count => format!("Documenti: {count}\n"),
    };
    for file in files.iter().take(MAX_NAMES) {
        let _ = writeln!(text, "- {}", show(file));
    }
    if files.len() > MAX_NAMES {
        text += "- altri\n";
    }
    (None, text)
}

/// L'inizio del testo, e vero se è tutto. `None` se non è testo.
fn read(file: &Path) -> Option<(String, bool)> {
    let mut data = Vec::new();
    let file = File::open(file).ok()?;
    file.take(MAX_TEXT + 1).read_to_end(&mut data).ok()?;
    let is_whole = data.len() as u64 <= MAX_TEXT;
    data.truncate(MAX_TEXT as usize);
    let text = match str::from_utf8(&data) {
        Ok(text) => text,
        // L'ultima lettera può essere tagliata.
        Err(error) if !is_whole && error.error_len().is_none() => {
            str::from_utf8(&data[..error.valid_up_to()]).ok()?
        }
        Err(_) => return None,
    };
    let is_text = |letter: char| !letter.is_control() || matches!(letter, '\n' | '\r' | '\t');
    text.chars()
        .all(is_text)
        .then(|| (text.trim_end().to_owned(), is_whole))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str, files: &[(&str, &[u8])]) -> Self {
            let root = std::env::temp_dir().join(format!("nova-{name}-{}", std::process::id()));
            for (path, content) in files {
                let path = root.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, content).unwrap();
            }
            Self(root)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_the_named_document_is_read() {
        let folder = Folder::new(
            "documenti",
            &[
                ("diario.txt", b"Oggi piove."),
                ("Viaggi/diario di Lisbona.txt", b"Oggi sole."),
                (".cestino/segreto.txt", b"Eliminato"),
                ("foto.png", &[0x89, b'P', 0, 1]),
            ],
        );
        let ask = |question: &str| describe(&folder.0, question);
        let (name, text) = ask("Che cosa c'è nel diario?");
        assert_eq!(name.as_deref(), Some("diario.txt"));
        assert_eq!(text, "Testo di diario.txt:\nOggi piove.\n");
        // Il nome più preciso vince.
        let (name, _) = ask("Riassumi il DIARIO di Lisbona");
        assert_eq!(name.as_deref(), Some("Viaggi/diario di Lisbona.txt"));
        assert_eq!(
            ask("Descrivi la foto").1,
            "foto.png non è un documento di solo testo: non si può leggere.\n"
        );
        let (name, text) = ask("Quali documenti ho?");
        assert_eq!(name, None);
        assert_eq!(
            text,
            "Documenti: 3\n- diario.txt\n- foto.png\n- Viaggi/diario di Lisbona.txt\n"
        );
        // Ciò che è nascosto, come il cestino, non si nomina nemmeno.
        assert_eq!(ask("Leggi segreto").0, None);
    }

    #[test]
    fn a_long_document_is_cut_between_two_letters() {
        let folder = Folder::new("lungo", &[("lungo.txt", "è".repeat(5000).as_bytes())]);
        let (text, is_whole) = read(&folder.0.join("lungo.txt")).unwrap();
        assert!(!is_whole);
        assert_eq!(text, "è".repeat(MAX_TEXT as usize / 2));
        assert_eq!(
            describe(&folder.0.join("assente"), "ciao").1,
            "Non ci sono documenti.\n"
        );
    }
}

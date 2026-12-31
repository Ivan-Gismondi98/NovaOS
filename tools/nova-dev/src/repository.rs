//! Indice di un archivio di pacchetti, e server di prova.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufRead, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use nova_app_manifest::Processor;
use nova_package::{PREFIX, Package, SecretKey, is_successor};
use nova_repository::{Entry, FILE, Index, is_valid_path};

use crate::Error;
use crate::cli::RepositoryOptions;
use crate::package::read_key;

const DAY: u64 = 24 * 60 * 60;
/// Contiene il nome di un file che arriva solo per metà, se non lo si chiede dal byte a cui ci si è interrotti.
pub(crate) const CUT: &str = "interrotto.txt";
/// Creato quando qualcuno riprende quel file.
pub(crate) const RESUMED: &str = "ripreso.txt";

pub(crate) fn create(options: &RepositoryOptions) -> Result<(), Error> {
    let key = read_key(&options.key)?;
    let index = write(&options.folder, &options.name, options.days, &key)?;
    println!(
        "Indice {} creato: {} applicazioni, valido {} giorni\nChiave pubblica: {}",
        index.number,
        index.entries.len(),
        options.days,
        key.public()
    );
    Ok(())
}

/// Scrive l'indice dei pacchetti in `folder`, con la versione più recente di ogni applicazione per ogni processore.
pub(crate) fn write(folder: &Path, name: &str, days: u32, key: &SecretKey) -> Result<Index, Error> {
    let mut entries = BTreeMap::<(String, Processor), Entry>::new();
    for file in fs::read_dir(folder)? {
        let file = file?;
        let path = file.file_name();
        let path = path.to_str().ok_or("nome di file non valido")?;
        if path == FILE || Path::new(path).extension() != Some("nova".as_ref()) {
            continue;
        }
        if !is_valid_path(path) {
            return Err(format!("nome non ammesso in un archivio: {path}").into());
        }
        let entry = read(&file.path(), path)?;
        let name = entry.manifest.name.clone();
        let place = (name.clone(), entry.manifest.processor);
        if let Some(other) = entries.get(&place) {
            // Chi la pubblica deve restare lo stesso, o essere autorizzato: altrimenti nessuno potrebbe aggiornarla.
            let is_newer = other.manifest.version < entry.manifest.version;
            let (old, new) = if is_newer {
                (other, &entry)
            } else {
                (&entry, other)
            };
            if old.key != new.key && !is_successor(&new.manifest, &new.key, &old.key) {
                return Err(format!("{name} ha pacchetti con chiavi diverse").into());
            }
            if other.manifest.version >= entry.manifest.version {
                continue;
            }
        }
        entries.insert(place, entry);
    }
    let path = folder.join(FILE);
    let number = match fs::read(&path) {
        Ok(data) => {
            let previous = Index::parse_any(&data, &key.public());
            let previous = previous
                .map_err(|error| format!("{} non è di questa chiave: {error:?}", path.display()))?;
            previous.number + 1
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => 1,
        Err(error) => return Err(error.into()),
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let mut index = Index {
        name: name.into(),
        number,
        expires: now + u64::from(days) * DAY,
        entries: entries.into_values().collect(),
    };
    let data = index
        .build(key)
        .map_err(|error| format!("indice non creato: {error:?}"))?;
    let partial = folder.join("indice.parziale");
    fs::write(&partial, data)?;
    fs::rename(&partial, &path)?;
    Ok(index)
}

fn read(file: &Path, path: &str) -> Result<Entry, Error> {
    let wrong = |error| format!("{}: {error:?}", file.display());
    let mut content = File::open(file)?;
    let length = content.metadata()?.len();
    let mut head = vec![0; PREFIX];
    content.read_exact(&mut head)?;
    let prefix = head.first_chunk().ok_or("pacchetto troppo corto")?;
    let total = nova_package::head_length(prefix).map_err(wrong)?;
    head.resize(total, 0);
    content.read_exact(&mut head[PREFIX..])?;
    let package = Package::parse(&head).map_err(wrong)?;
    if length != total as u64 + package.content_length() {
        return Err(format!("{} è incompleto", file.display()).into());
    }
    Ok(Entry {
        manifest: package.manifest,
        manifest_text: package.manifest_text,
        key: package.key,
        length,
        path: path.into(),
    })
}

/// Risponde alla richiesta HTTP che arriva dall'ingresso con un file di `folder`. Lo avvia QEMU per ogni
/// connessione dello scenario `archivio`.
pub(crate) fn respond(folder: &Path) -> Result<(), Error> {
    respond_to(folder, &mut io::stdin().lock(), &mut io::stdout().lock())
}

pub(crate) fn respond_to(
    folder: &Path,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<(), Error> {
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        input.read_line(&mut line)?;
        if line.trim().is_empty() {
            break;
        }
        lines.push(line);
    }
    let request: Vec<&str> = lines.first().map_or(Vec::new(), |l| l.split(' ').collect());
    let path = match request[..] {
        ["GET", path, _] => path.strip_prefix("/archivio/"),
        _ => None,
    };
    let file = path
        .filter(|path| is_valid_path(path))
        .and_then(|path| File::open(folder.join(path)).ok());
    if let Some(mut file) = file {
        let total = file.metadata()?.len();
        let start = lines
            .iter()
            .find_map(|line| line.strip_prefix("Range: bytes=")?.split('-').next())
            .and_then(|start| start.parse().ok())
            .filter(|start| (1..total).contains(start));
        if let Some(start) = start {
            file.seek(SeekFrom::Start(start))?;
            fs::write(folder.join(RESUMED), start.to_string())?;
            write!(
                output,
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{}/{total}\r\n\r\n",
                total - start,
                total - 1
            )?;
        } else {
            write!(output, "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\n\r\n")?;
        }
        let is_cut = start.is_none()
            && fs::read_to_string(folder.join(CUT)).is_ok_and(|cut| path == Some(cut.as_str()));
        let length = if is_cut { total / 2 } else { total };
        io::copy(&mut file.take(length), output)?;
    } else {
        output.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")?;
    }
    output.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{env, process};

    use super::*;
    use crate::package;

    #[test]
    fn an_index_lists_the_latest_versions() {
        let root = env::temp_dir().join(format!("nova-repository-{}", process::id()));
        let (source, archive) = (root.join("editor"), root.join("archivio"));
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&archive).unwrap();
        fs::write(source.join("programma"), "prova").unwrap();
        let owner = SecretKey::new(&[1; 32]);
        let create = |version: &str, key| {
            let manifest = format!(
                "identificativo = editor\nnome = Editor\nversione = {version}\neditore = Anna\n"
            );
            fs::write(source.join("applicazione.txt"), manifest).unwrap();
            let output = archive.join(format!("editor-{version}.nova"));
            package::write(&source, key, &output).unwrap();
        };
        create("1.10.0", &owner);
        create("1.9.0", &owner);
        let key = SecretKey::new(&[9; 32]);
        let index = write(&archive, "Prova", 30, &key).unwrap();
        let [entry] = &index.entries[..] else {
            panic!("voci inattese: {index:?}");
        };
        assert_eq!((index.number, &*entry.path), (1, "editor-1.10.0.nova"));
        assert_eq!(write(&archive, "Prova", 30, &key).unwrap().number, 2);
        // Un'altra chiave non può proseguire lo stesso archivio, né un'altra persona la stessa applicazione.
        assert!(write(&archive, "Prova", 30, &owner).is_err());

        let respond = |request: &str| {
            let mut output = Vec::new();
            respond_to(&archive, &mut request.as_bytes(), &mut output).unwrap();
            output
        };
        let found = respond("GET /archivio/editor-1.9.0.nova HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(found.starts_with(b"HTTP/1.1 200 OK\r\n") && found.ends_with(b"prova"));
        for path in ["assente", "../editor/programma", ""] {
            let missing = respond(&format!("GET /archivio/{path} HTTP/1.1\r\n\r\n"));
            assert!(missing.starts_with(b"HTTP/1.1 404"), "{path}");
        }

        // Interrotto a metà, riprende da dove lo si chiede.
        fs::write(archive.join(CUT), "editor-1.9.0.nova").unwrap();
        let content = fs::read(archive.join("editor-1.9.0.nova")).unwrap();
        let (length, half) = (content.len(), content.len() / 2);
        let cut = respond("GET /archivio/editor-1.9.0.nova HTTP/1.1\r\n\r\n");
        assert!(cut.ends_with(&content[..half]) && !archive.join(RESUMED).exists());
        let rest = respond(&format!(
            "GET /archivio/editor-1.9.0.nova HTTP/1.1\r\nRange: bytes={half}-\r\n\r\n"
        ));
        let expected = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {half}-{}/{length}\r\n\r\n",
            length - half,
            length - 1
        );
        assert_eq!(rest, [expected.as_bytes(), &content[half..]].concat());
        assert!(archive.join(RESUMED).exists());

        create("2.0.0", &key);
        assert!(write(&archive, "Prova", 30, &key).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}

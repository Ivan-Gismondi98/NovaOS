//! Porta i programmi appena compilati nel disco di `cargo nova desktop`, senza toccare utenti, file e applicazioni
//! scaricate.
//!
//! Si lavora su una copia, che prende il posto del disco solo dopo averla controllata. Quello di prima resta accanto.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{Error, disk, image, volume};

/// Le stesse di `services/nova-system`, `volumes.rs`: tutto il resto appartiene agli utenti e ai servizi.
const FOLDERS: [&str; 6] = [
    "servizi",
    "programmi",
    "aggiornamenti",
    "sfondi",
    "suoni",
    "voce",
];

/// `content` è il contenuto di un disco nuovo.
pub(crate) fn refresh(directory: &Path, content: &Path) -> Result<(), Error> {
    let path = disk::path(directory, 0);
    let volume = directory.join("aggiornato.img");
    let disk = File::open(&path)?;
    let size = disk.metadata()?.len();
    let length = size - volume::REST;
    copy(&disk, volume::VOLUME.start, &volume, length)?;

    // Il disco può essere stato chiuso male.
    repair(&volume)?;
    let mut requests = String::new();
    let mut files = Vec::new();
    for folder in FOLDERS {
        if content.join(folder).is_dir() {
            list(
                &volume,
                content,
                Path::new(folder),
                &mut requests,
                &mut files,
            )?;
        }
    }
    debugfs(&volume, &requests)?;
    image::execute(Command::new("e2fsck").arg("-fn").arg(&volume))?;
    check(directory, &volume, content, &files)?;

    // Il resto del disco non cambia.
    let start = volume::VOLUME.start;
    let new = path.with_extension("nuovo");
    copy(&disk, 0, &new, start)?;
    let target = File::options().write(true).open(&new)?;
    target.set_len(size)?;
    volume::copy_used((&File::open(&volume)?, 0), (&target, start), length)?;
    let end = start + length;
    volume::copy_used((&disk, end), (&target, end), size - end)?;
    target.sync_all()?;
    // Quello di prima resta fino alla volta successiva.
    fs::rename(&path, path.with_extension("prima"))?;
    fs::rename(new, path)?;
    fs::remove_file(volume)?;
    Ok(())
}

/// Copia una parte del disco in un file nuovo.
fn copy(disk: &File, first: u64, target: &Path, length: u64) -> Result<(), Error> {
    let target = File::create(target)?;
    target.set_len(length)?;
    volume::copy_used((disk, first), (&target, 0), length)
}

/// `e2fsck` risponde uno quando ha sistemato tutto.
fn repair(volume: &Path) -> Result<(), Error> {
    let status = Command::new("e2fsck").arg("-fp").arg(volume).status()?;
    match status.code() {
        Some(0 | 1) => Ok(()),
        _ => Err(format!("il disco va riparato prima ({status})").into()),
    }
}

/// Nomi in una cartella del disco. Una che non esiste è vuota.
fn names(volume: &Path, folder: &str) -> Result<Vec<String>, Error> {
    let output = Command::new("debugfs")
        .args(["-R", &format!("ls -p \"/{folder}\"")])
        .arg(volume)
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("impossibile avviare debugfs: {error}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    // Dopo la prima barra: numero, permessi, proprietario, gruppo e nome.
    let names = text.lines().filter_map(|line| line.split('/').nth(5));
    Ok(names.map(String::from).collect())
}

/// Richieste per `debugfs`.
fn list(
    volume: &Path,
    content: &Path,
    folder: &Path,
    requests: &mut String,
    files: &mut Vec<PathBuf>,
) -> Result<(), Error> {
    let text = |path: &Path| {
        let text = path.to_str().filter(|text| !text.contains(['"', '\n']));
        text.map(String::from)
            .ok_or_else(|| format!("nome non utilizzabile: {}", path.display()))
    };
    let target = text(folder)?;
    let old = names(volume, &target)?;
    // Una cartella che esiste contiene almeno se stessa.
    if old.is_empty() {
        *requests += &format!("mkdir \"/{target}\"\n");
    }
    let mut entries = fs::read_dir(content.join(folder))?
        .map(|entry| Ok(entry?.file_name()))
        .collect::<Result<Vec<_>, Error>>()?;
    entries.sort();
    for name in entries {
        let path = folder.join(&name);
        let source = content.join(&path);
        if source.is_dir() {
            list(volume, content, &path, requests, files)?;
            continue;
        }
        let (source, name) = (text(&fs::canonicalize(source)?)?, text(name.as_ref())?);
        // La scrittura avviene nella cartella attuale.
        *requests += &format!("cd \"/{target}\"\n");
        if old.contains(&name) {
            *requests += &format!("rm \"{name}\"\n");
        }
        *requests += &format!("write \"{source}\" \"{name}\"\n");
        files.push(path);
    }
    Ok(())
}

fn debugfs(volume: &Path, requests: &str) -> Result<(), Error> {
    let mut child = Command::new("debugfs")
        .args(["-w", "-f", "-"])
        .arg(volume)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        // Non dice se una richiesta è fallita: lo scopre il controllo che segue.
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("impossibile avviare debugfs: {error}"))?;
    let mut input = child.stdin.take().ok_or("debugfs non ascolta")?;
    input.write_all(requests.as_bytes())?;
    drop(input);
    let status = child.wait()?;
    if !status.success() {
        return Err(format!("debugfs non riuscito ({status})").into());
    }
    Ok(())
}

/// Rilegge dal disco ogni file scritto.
fn check(directory: &Path, volume: &Path, content: &Path, files: &[PathBuf]) -> Result<(), Error> {
    let written = directory.join("riletto");
    if written.exists() {
        fs::remove_dir_all(&written)?;
    }
    for folder in FOLDERS {
        fs::create_dir_all(&written)?;
        if content.join(folder).is_dir() {
            let request = format!("rdump \"/{folder}\" \"{}\"", written.display());
            image::execute(
                Command::new("debugfs")
                    .args(["-R", &request])
                    .arg(volume)
                    .stderr(Stdio::null()),
            )?;
        }
    }
    for file in files {
        if fs::read(content.join(file))? != fs::read(written.join(file)).unwrap_or_default() {
            return Err(format!("non aggiornato: {}", file.display()).into());
        }
    }
    println!("Aggiornati {} file del sistema.", files.len());
    fs::remove_dir_all(written)?;
    Ok(())
}

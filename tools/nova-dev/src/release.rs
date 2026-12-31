//! File di una nuova versione del sistema, da pubblicare in una cartella. Qui non si pubblica nulla.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use nova_package::SecretKey;
use nova_system_image::{Announcement, Image, PREFIX, Processor, head_length};

use crate::cli::ReleaseOptions;
use crate::package::read_key;
use crate::{Error, dependencies, image, portable, progress, scenario, volume};

const DAY: u64 = 24 * 60 * 60;
/// Licenze di NOVA OS e delle librerie che contiene.
const LICENSES: &str = "licenze.txt";
/// Un file di GitHub Releases deve essere più piccolo.
const MAX_LENGTH: u64 = 2 << 30;
/// Inizio dei nomi dei file con le condizioni di una libreria.
const LICENSE_NAMES: [&str; 5] = ["license", "licence", "copying", "copyright", "notice"];

pub(crate) fn create(options: &ReleaseOptions) -> Result<(), Error> {
    let root = progress::root();
    let key = match &options.key {
        Some(path) => real_key(path, &root)?,
        None => volume::system_key(),
    };
    let folder = &options.folder;
    fs::create_dir_all(folder)?;
    let mut announcement = Announcement {
        processor: Processor::X86_64,
        version: options.version,
        expires: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs()
            + u64::from(options.days) * DAY,
        length: 0,
    };
    let path = folder.join(announcement.image());
    if !path.exists() {
        let (licenses, missing) = licenses(&root)?;
        if !missing.is_empty() {
            println!("Librerie senza il testo della licenza, da aggiungere a mano: {missing:?}");
        }
        write(&folder.join(LICENSES), licenses.as_bytes())?;
        write(&path, &build(options.version, &key)?)?;
    }
    announcement.length = check(&path, options.version, &key)?;
    // Per ultimo: finché manca, nessuno cerca l'immagine.
    write(
        &folder.join(Announcement::file(Processor::X86_64)),
        &announcement.build(&key),
    )?;
    println!(
        "{}: {} byte, annuncio valido {} giorni\nChiave pubblica: {}",
        path.display(),
        announcement.length,
        options.days,
        key.public()
    );
    if options.key.is_none() {
        println!("Firmata con la chiave di prova, che chiunque conosce: non va pubblicata.");
    }
    Ok(())
}

/// Legge la chiave di una versione da pubblicare, se nulla lo impedisce.
fn real_key(path: &Path, root: &Path) -> Result<SecretKey, Error> {
    let key = read_key(path)?;
    if key.public() == volume::system_key().public() {
        return Err("la chiave di prova non può firmare una versione da pubblicare".into());
    }
    if !root.join("LICENSE").exists() {
        return Err(
            "la licenza di NOVA OS non è ancora scelta (A-01): si possono preparare solo versioni di prova, con --test"
                .into(),
        );
    }
    Ok(key)
}

fn build(version: [u32; 3], key: &SecretKey) -> Result<Vec<u8>, Error> {
    let boot_image = image::create(&scenario::PORTABLE)?;
    let work = boot_image.with_extension("versione");
    portable::recreate(&work)?;
    let (system, _) = portable::system_volume(&work, &key.public())?;
    let boot = work.join("avvio.img");
    image::seal(&boot_image, &system, &boot)?;
    let parts = [fs::read(boot)?, fs::read(system)?];
    fs::remove_dir_all(&work)?;
    nova_system_image::build(version, Processor::X86_64, [&parts[0], &parts[1]], key)
        .map_err(|error| format!("immagine non creata: {error:?}").into())
}

/// Controlla l'intestazione come farà chi la scarica, e restituisce i byte del file.
fn check(path: &Path, version: [u32; 3], key: &SecretKey) -> Result<u64, Error> {
    let wrong = |error| format!("{}: {error:?}", path.display());
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let mut head = vec![0; PREFIX];
    file.read_exact(&mut head)?;
    let prefix = head.first_chunk().ok_or("immagine troppo corta")?;
    head.resize(head_length(prefix).map_err(wrong)?, 0);
    file.read_exact(&mut head[PREFIX..])?;
    let image = Image::parse(&head, &key.public()).map_err(wrong)?;
    if image.version != version || length != head.len() as u64 + image.content_length() {
        return Err(format!(
            "{} non è completa, o è di un'altra versione",
            path.display()
        )
        .into());
    }
    if length >= MAX_LENGTH {
        return Err(format!("{} supera 2 GiB: GitHub non la accetta", path.display()).into());
    }
    Ok(length)
}

/// Un errore a metà non deve lasciare un file incompleto con il nome definitivo.
pub(crate) fn write(path: &Path, content: &[u8]) -> Result<(), Error> {
    let partial = path.with_extension("parziale");
    fs::write(&partial, content)?;
    Ok(fs::rename(&partial, path)?)
}

/// Unisce l'inventario e i testi delle licenze. Restituisce anche le librerie di cui non si trova il testo.
fn licenses(root: &Path) -> Result<(String, Vec<String>), Error> {
    let mut files = vec![root.join("LICENSE")];
    files.retain(|file| file.exists());
    files.extend(sorted(&root.join("LICENSES"))?);
    for folder in [
        "voice/nova-voice",
        "graphics/nova-renderer/assets",
        "graphics/rusty-terminal/assets",
    ] {
        files.extend(license_files(&root.join(folder))?);
    }
    let mut text = String::new();
    for file in files {
        add(&mut text, &file, file.strip_prefix(root)?)?;
    }

    let missing = add_libraries(&mut text, root, &dependencies::PROJECTS)?;
    Ok((text, missing))
}

/// Aggiunge le condizioni delle librerie di alcuni progetti. Restituisce quelle di cui non si trova il testo.
pub(crate) fn add_libraries(
    text: &mut String,
    root: &Path,
    projects: &[&str],
) -> Result<Vec<String>, Error> {
    let mut libraries = BTreeSet::new();
    for project in projects {
        let lock = fs::read_to_string(root.join(project).join("Cargo.lock"))?;
        libraries.extend(dependencies::libraries(&lock));
    }
    let sources = sources()?;
    let mut missing = Vec::new();
    for (name, version) in libraries {
        let library = format!("{name}-{version}");
        let folder = sources.iter().map(|source| source.join(&library));
        let files = match folder.into_iter().find(|folder| folder.exists()) {
            Some(folder) => license_files(&folder)?,
            None => Vec::new(),
        };
        if files.is_empty() {
            missing.push(library);
            continue;
        }
        for file in files {
            let name = Path::new(&library).join(file.file_name().unwrap_or_default());
            add(text, &file, &name)?;
        }
    }
    Ok(missing)
}

pub(crate) fn add(text: &mut String, file: &Path, name: &Path) -> Result<(), Error> {
    let content = fs::read(file)?;
    text.push_str(&format!("===== {} =====\n\n", name.display()));
    text.push_str(String::from_utf8_lossy(&content).trim_end());
    text.push_str("\n\n");
    Ok(())
}

/// Cartelle in cui Cargo conserva i sorgenti delle librerie.
fn sources() -> Result<Vec<PathBuf>, Error> {
    let home = std::env::var_os("CARGO_HOME").map(PathBuf::from);
    let home = home
        .or_else(|| Some(std::env::home_dir()?.join(".cargo")))
        .ok_or("cartella di Cargo non trovata")?;
    sorted(&home.join("registry/src"))
}

fn license_files(folder: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut files = sorted(folder)?;
    files.retain(|file| {
        let name = file.file_name().unwrap_or_default();
        let name = name.to_string_lossy().to_lowercase();
        let is_license = LICENSE_NAMES.iter().any(|start| name.starts_with(start));
        file.is_file() && (is_license || name.starts_with("unlicense") || name.starts_with("ofl"))
    });
    Ok(files)
}

fn sorted(folder: &Path) -> Result<Vec<PathBuf>, Error> {
    let entries = fs::read_dir(folder)?.map(|entry| Ok(entry?.path()));
    let mut paths = entries.collect::<Result<Vec<_>, Error>>()?;
    paths.sort();
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use std::{env, process};

    use super::*;

    #[test]
    fn only_complete_images_are_announced() {
        let folder = env::temp_dir().join(format!("nova-release-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        let mut options = ReleaseOptions {
            folder: folder.clone(),
            version: [1, 2, 3],
            key: None,
            days: 1,
        };
        let image = |version, key: &SecretKey| {
            nova_system_image::build(
                version,
                Processor::X86_64,
                [&[1; 1000][..], &[2; 2000]],
                key,
            )
            .unwrap()
        };
        let path = folder.join("sistema-1.2.3.nova");
        let key = volume::system_key();
        let whole = image([1, 2, 3], &key);
        fs::write(&path, &whole).unwrap();
        create(&options).unwrap();
        let data = fs::read(folder.join(Announcement::file(Processor::X86_64))).unwrap();
        let data = data.first_chunk().unwrap();
        let announcement = Announcement::parse(data, &key.public(), 0).unwrap();
        assert_eq!(announcement.version, [1, 2, 3]);
        assert_eq!(announcement.length, whole.len() as u64);

        for wrong in [
            whole[1..].to_vec(),
            whole[..whole.len() - 1].to_vec(),
            image([1, 2, 4], &key),
            image([1, 2, 3], &SecretKey::new(&[5; 32])),
        ] {
            fs::write(&path, wrong).unwrap();
            assert!(create(&options).is_err());
        }

        // La chiave di prova non diventa vera perché sta in un file.
        let file = folder.join("chiave");
        fs::write(&file, "04".repeat(32)).unwrap();
        options.key = Some(file.clone());
        let error = create(&options).unwrap_err().to_string();
        assert!(error.contains("chiave di prova"), "{error}");
        fs::write(&file, "05".repeat(32)).unwrap();
        let error = real_key(&file, &folder).err().unwrap().to_string();
        assert!(error.contains("A-01"), "{error}");
        fs::write(folder.join("LICENSE"), "prova").unwrap();
        assert!(real_key(&file, &folder).is_ok());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn licenses_cover_what_the_system_contains() {
        let (text, _) = licenses(&progress::root()).unwrap();
        for expected in [
            "===== LICENSES/voce.md =====",
            "===== voice/nova-voice/LICENSE =====",
            "===== ucs2-0.3.3/",
            "SIL OPEN FONT LICENSE",
        ] {
            assert!(text.contains(expected), "{expected}");
        }
    }
}

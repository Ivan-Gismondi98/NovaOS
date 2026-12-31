//! Creazione di chiavi e pacchetti firmati.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, ErrorKind, Read, Write};
use std::path::Path;

use nova_app_manifest::{Kind, Manifest, PROGRAM, Processor};
use nova_package::{
    File as Entry, Fingerprint, Package, PublicKey, SecretKey, hand_over, is_successor,
    is_valid_path,
};

use crate::Error;

/// Byte copiati alla volta.
const CHUNK: usize = 64 << 10;

/// Crea una chiave, che solo chi possiede il file può leggere. Non sostituisce un file esistente: senza la
/// vecchia chiave non si potrebbero più aggiornare le applicazioni già pubblicate.
pub fn create_key(path: &Path) -> Result<(), Error> {
    let mut bytes = [0; 32];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    writeln!(file, "{}", hex(&bytes))?;
    println!(
        "Chiave creata: {}\nChiave pubblica: {}\nConservala al sicuro e fuori dal repository: serve per ogni aggiornamento.",
        path.display(),
        SecretKey::new(&bytes).public()
    );
    Ok(())
}

/// Crea il pacchetto dell'applicazione in `folder` e ne scrive il riassunto.
pub fn create(folder: &Path, key: &Path, output: &Path) -> Result<(), Error> {
    let key = read_key(key)?;
    let package = write(folder, &key, output)?;
    println!(
        "Pacchetto creato: {} ({} {}, {} file)\nChiave pubblica: {}",
        output.display(),
        package.manifest.name,
        package.manifest.version,
        package.files.len(),
        package.key
    );
    Ok(())
}

/// Aggiunge al manifesto l'autorizzazione della vecchia chiave per quella nuova.
pub fn change_key(folder: &Path, key: &Path, new: &str) -> Result<(), Error> {
    let old = read_key(key)?;
    let new = PublicKey::parse(new).ok_or("--new non è una chiave pubblica")?;
    let path = folder.join(nova_app_manifest::FILE);
    let text = fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let wrong = |error| format!("manifesto errato: {error:?}");
    let name = Manifest::parse(&text).map_err(wrong)?.name;
    let text = format!("{}\n{}\n", text.trim_end(), hand_over(&name, &old, &new));
    let manifest = Manifest::parse(&text).map_err(wrong)?;
    if !is_successor(&manifest, &new, &old.public()) {
        return Err("la vecchia chiave ha già ceduto l'applicazione, o è uguale alla nuova".into());
    }
    // Un errore a metà non deve rovinare il manifesto.
    let partial = folder.join(".applicazione.parziale");
    fs::write(&partial, text)?;
    fs::rename(&partial, &path)?;
    println!(
        "{} aggiornato: da ora i pacchetti di {name} vanno firmati con la nuova chiave.\nLa riga aggiunta deve restare anche nelle versioni successive.",
        path.display()
    );
    Ok(())
}

pub fn read_key(path: &Path) -> Result<SecretKey, Error> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let bytes = from_hex(text.trim())
        .ok_or_else(|| format!("{} non contiene una chiave", path.display()))?;
    Ok(SecretKey::new(&bytes))
}

/// Crea in `output` il pacchetto dell'applicazione in `folder`.
pub fn write(folder: &Path, key: &SecretKey, output: &Path) -> Result<Package, Error> {
    let manifest = folder.join(nova_app_manifest::FILE);
    let manifest = fs::read_to_string(&manifest)
        .map_err(|error| format!("{}: {error}", manifest.display()))?;
    // Prima dei file, che possono essere molti.
    let parsed =
        Manifest::parse(&manifest).map_err(|error| format!("manifesto errato: {error:?}"))?;
    check_processor(folder, &parsed)?;
    let mut files = Vec::new();
    collect(folder, "", &mut files)?;
    let head = nova_package::build(&manifest, &mut files, key)
        .map_err(|error| format!("pacchetto non creato: {error:?}"))?;

    // Un errore a metà non deve lasciare un pacchetto incompleto con il nome definitivo.
    let mut partial = output.as_os_str().to_owned();
    partial.push(".parziale");
    let mut target = BufWriter::new(File::create(&partial)?);
    target.write_all(&head)?;
    for file in &files {
        let copied = copy(&folder.join(&file.path), &mut target)?;
        if copied != (file.length, file.fingerprint) {
            fs::remove_file(&partial)?;
            return Err(format!("{} è cambiato durante la creazione", file.path).into());
        }
    }
    target.into_inner()?.sync_all()?;
    fs::rename(&partial, output)?;
    Package::parse(&head).map_err(|error| format!("pacchetto errato: {error:?}").into())
}

/// Aggiunge a `folder` la firma che avrebbe se venisse da un pacchetto, per installarla senza il servizio.
pub fn seal(folder: &Path, key: &SecretKey) -> Result<(), Error> {
    let manifest = fs::read_to_string(folder.join(nova_app_manifest::FILE))?;
    let parsed =
        Manifest::parse(&manifest).map_err(|error| format!("manifesto errato: {error:?}"))?;
    check_processor(folder, &parsed)?;
    let mut files = Vec::new();
    collect(folder, "", &mut files)?;
    let head = nova_package::build(&manifest, &mut files, key)
        .map_err(|error| format!("firma non creata: {error:?}"))?;
    fs::write(folder.join(nova_app_manifest::SEAL), head)?;
    Ok(())
}

/// Il programma deve essere per il processore dichiarato: chi installa il pacchetto si fida del manifesto.
fn check_processor(folder: &Path, manifest: &Manifest) -> Result<(), Error> {
    if manifest.kind != Kind::Application {
        return Ok(());
    }
    let mut start = Vec::new();
    match File::open(folder.join(PROGRAM)) {
        Ok(program) => program.take(20).read_to_end(&mut start)?,
        // Alla mancanza pensano le regole del pacchetto.
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    // Uno script va bene per tutti.
    if !start.starts_with(b"\x7fELF") {
        return Ok(());
    }
    let found = match start.get(18..) {
        Some([0x3e, 0]) => Some(Processor::X86_64),
        Some([0xb7, 0]) => Some(Processor::Arm64),
        _ => None,
    };
    if found != Some(manifest.processor) {
        return Err(format!(
            "il programma di «{}» non è per il processore {}: controlla `processore` nel manifesto",
            manifest.name,
            manifest.processor.name()
        )
        .into());
    }
    Ok(())
}

/// Aggiunge i file di `folder`, che nel pacchetto si trova in `prefix`.
fn collect(folder: &Path, prefix: &str, files: &mut Vec<Entry>) -> Result<(), Error> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let path = format!("{prefix}{}", name.display());
        if path == nova_app_manifest::FILE {
            continue;
        }
        if name.to_str().is_none() || !is_valid_path(&path) {
            return Err(format!("nome non ammesso: {path}").into());
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(&entry.path(), &format!("{path}/"), files)?;
        } else if kind.is_file() {
            let (length, fingerprint) = copy(&entry.path(), &mut io::sink())?;
            files.push(Entry {
                path,
                length,
                fingerprint,
            });
        } else {
            return Err(format!("{path} non è un file né una cartella").into());
        }
    }
    Ok(())
}

/// Copia un file e ne restituisce lunghezza e impronta.
fn copy(path: &Path, target: &mut impl Write) -> io::Result<(u64, [u8; 32])> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0; CHUNK];
    let mut fingerprint = Fingerprint::default();
    let mut length = 0;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok((length, fingerprint.finish()));
        }
        fingerprint.update(&buffer[..read]);
        target.write_all(&buffer[..read])?;
        length += read as u64;
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn from_hex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..][..2], 16).ok()?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use std::{env, process};

    use super::*;

    #[test]
    fn a_folder_becomes_a_package() {
        let root = env::temp_dir().join(format!("nova-package-{}", process::id()));
        let folder = root.join("editor");
        fs::create_dir_all(folder.join("aiuto")).unwrap();
        let manifest = "identificativo = editor\nnome = Editor\nversione = 1.0.0\neditore = Anna\n";
        fs::write(folder.join("applicazione.txt"), manifest).unwrap();
        fs::write(folder.join("programma"), vec![7; CHUNK + 1]).unwrap();
        fs::write(folder.join("aiuto/it.txt"), "Aiuto").unwrap();

        let key = root.join("chiave");
        create_key(&key).unwrap();
        assert!(create_key(&key).is_err());
        #[cfg(unix)]
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&key).unwrap().permissions())
                & 0o777,
            0o600
        );
        let key = read_key(&key).unwrap();

        let output = root.join("editor.nova");
        let package = write(&folder, &key, &output).unwrap();
        assert_eq!(package.key, key.public());
        let bytes = fs::read(&output).unwrap();
        let length = nova_package::head_length(bytes.first_chunk().unwrap()).unwrap();
        let (head, content) = bytes.split_at(length);
        assert_eq!(Package::parse(head).unwrap(), package);
        let paths: Vec<_> = package.files.iter().map(|file| &*file.path).collect();
        assert_eq!(paths, ["aiuto/it.txt", "programma"]);
        assert_eq!(content.len() as u64, package.content_length());
        assert!(content.starts_with(b"Aiuto\x07"));

        // Solo la nuova chiave può firmare, dopo il cambio.
        let next = SecretKey::new(&[9; 32]);
        let change = || change_key(&folder, &root.join("chiave"), &next.public().to_string());
        change().unwrap();
        assert!(change().is_err());
        assert!(write(&folder, &key, &output).is_err());
        let package = write(&folder, &next, &output).unwrap();
        assert!(is_successor(&package.manifest, &package.key, &key.public()));

        // Il programma è per il processore che il manifesto dichiara.
        let other = root.join("altro");
        fs::create_dir_all(&other).unwrap();
        let mut elf = Vec::from(b"\x7fELF");
        elf.resize(64, 0);
        for (machine, line, is_right) in [
            (0x3e, "", true),
            (0xb7, "", false),
            (0x3e, "processore = arm64\n", false),
            (0xb7, "processore = arm64\n", true),
            (0xf3, "", false),
        ] {
            elf[18] = machine;
            fs::write(other.join(PROGRAM), &elf).unwrap();
            let text = format!("{manifest}{line}");
            fs::write(other.join(nova_app_manifest::FILE), text).unwrap();
            assert_eq!(write(&other, &key, &output).is_ok(), is_right, "{line}");
            assert_eq!(seal(&other, &key).is_ok(), is_right, "{line}");
            let _ = fs::remove_file(other.join(nova_app_manifest::SEAL));
        }

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/", folder.join("collegamento")).unwrap();
            assert!(write(&folder, &next, &output).is_err());
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_key_is_64_digits() {
        assert_eq!(from_hex(&"0f".repeat(32)), Some([15; 32]));
        for text in [
            "",
            "0f",
            &"0g".repeat(32),
            &"+f".repeat(32),
            &"è".repeat(32),
        ] {
            assert_eq!(from_hex(text), None);
        }
    }
}

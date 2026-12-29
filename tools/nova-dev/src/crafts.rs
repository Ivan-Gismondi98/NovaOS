//! Pacchetti delle applicazioni di ArtCraft: il programma ufficiale per Linux, non modificato, e le librerie di Ubuntu con
//! cui disegna senza scheda grafica. Non fanno parte del sistema: chi le vuole le installa.
//!
//! Versioni e impronte sono fissate qui. Le applicazioni e le loro prove sono in docs/apps/artcraft.md.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::engine::owner;
use crate::package::{self, read_key};
use crate::release::{add, write};
use crate::{Error, image, limine, linux, progress, volume};

pub(crate) struct Craft {
    pub(crate) name: &'static str,
    title: &'static str,
    description: &'static str,
    version: &'static str,
    sha256: &'static str,
    /// MiB che può usare.
    memory: u32,
}

pub(crate) const CRAFTS: [Craft; 4] = [
    Craft {
        name: "wordcraft",
        title: "WordCraft",
        description: "Scrive documenti e apre quelli di Word",
        version: "0.22.0",
        sha256: "44e619c10939af38dc94b10a5092f3d427899b1dafad6119a5b82aea800d6293",
        memory: 1536,
    },
    Craft {
        name: "gridcraft",
        title: "GridCraft",
        description: "Fogli di calcolo, anche quelli di Excel",
        version: "0.20.0",
        sha256: "c990bb81168d50382ac5194b09cb93db4cd37a21ccd517c190f5557f57233165",
        memory: 1536,
    },
    Craft {
        name: "deckcraft",
        title: "DeckCraft",
        description: "Presentazioni, anche quelle di PowerPoint",
        version: "0.21.0",
        sha256: "d2a1687892d614aa22e727b9b90d459ce563fc2709c7a3f47462cf70e164a65e",
        memory: 1536,
    },
    Craft {
        name: "pdfcraft",
        title: "PDFCraft",
        description: "Legge, unisce e modifica i PDF",
        version: "0.23.2",
        sha256: "82285d45bd9ca450ac4531328d45bb25f1a6063ce9a8ef3e80ca76578ea4857e",
        memory: 1536,
    },
];
/// Posizioni in [`CRAFTS`].
pub(crate) const WORDCRAFT: usize = 0;
pub(crate) const GRIDCRAFT: usize = 1;
pub(crate) const DECKCRAFT: usize = 2;
pub(crate) const PDFCRAFT: usize = 3;

const SOURCE: &str = "https://github.com/storytold";
const PUBLISHER: &str = "ArtCraft Team";
/// Disegna con il processore ciò che di solito fa una scheda grafica.
const DRIVER: &str = "libvulkan_lvp.so";
/// Il programma le carica durante l'esecuzione, quindi non risultano tra le sue.
const LOADED: [&str; 5] = [
    DRIVER,
    "libvulkan.so.1",
    "libwayland-client.so.0",
    "libwayland-cursor.so.0",
    "libxkbcommon.so.0",
];
/// Dice alla seconda di usare la prima.
const DRIVERS: &str = "usr/share/vulkan/icd.d/lvp_icd.json";
/// Le disposizioni della tastiera, senza le quali il programma si interrompe.
const KEYBOARD: &str = "usr/share/X11/xkb";
/// Spazio da aggiungere al disco di una macchina virtuale.
pub(crate) const SPACE: u64 = 700 << 20;

pub(crate) fn find(name: &str) -> Result<&'static Craft, Error> {
    let craft = CRAFTS.iter().find(|craft| craft.name == name);
    craft.ok_or_else(|| {
        let names: Vec<&str> = CRAFTS.iter().map(|craft| craft.name).collect();
        format!(
            "applicazione sconosciuta: {name}. Ci sono: {}",
            names.join(", ")
        )
        .into()
    })
}

fn output() -> PathBuf {
    progress::root().join("target/nova/artcraft")
}

impl Craft {
    fn manifest(&self) -> String {
        let Self {
            name,
            title,
            description,
            version,
            memory,
            ..
        } = self;
        format!(
            "identificativo = {name}\nnome = {title}\nversione = {version}\neditore = {PUBLISHER}\n\
             descrizione = {description}\nambiente = linux\nfinestre = sì\nmemoria = {memory}\n\
             permesso = documenti: Aprire i tuoi file\n\
             permesso = modifica-documenti: Salvare i tuoi file\n\
             permesso = appunti: Incollare ciò che hai copiato\n"
        )
    }

    /// Cartella dell'applicazione installata, preparata da [`create`].
    pub(crate) fn folder(&self) -> Result<PathBuf, Error> {
        let folder = output().join(self.name);
        if folder.join(nova_app_manifest::SEAL).exists() {
            return Ok(folder);
        }
        Err(format!(
            "{} non è pronto: cargo nova craft {} --test",
            self.title, self.name
        )
        .into())
    }

    /// Contenuto di un documento, letto dal programma ufficiale da riga di comando.
    pub(crate) fn read(&self, command: &[&str], document: &Path) -> Result<String, Error> {
        let Self { name, version, .. } = self;
        let program = output().join(format!(
            "originali/{name}-{version}-linux-x86_64/bin/{name}-cli"
        ));
        let result = Command::new(program).args(command).arg(document).output()?;
        if !result.status.success() {
            return Err(String::from_utf8_lossy(&result.stderr).into_owned().into());
        }
        Ok(String::from_utf8(result.stdout)?)
    }

    /// Cartella con il programma ufficiale, controllato.
    fn download(&self, output: &Path) -> Result<PathBuf, Error> {
        let Self { name, version, .. } = self;
        let title = format!("{name}-{version}-linux-x86_64");
        let archive = output.join(format!("{title}.tar.gz"));
        let folder = output.join("originali");
        let url = format!("{SOURCE}/{name}/releases/download/v{version}/{title}.tar.gz");
        unpack(&url, &archive, self.sha256, &folder)?;
        Ok(folder.join(title))
    }
}

/// I pacchetti che [`create`] ha preparato.
pub(crate) fn packages() -> impl Iterator<Item = PathBuf> {
    CRAFTS.iter().filter_map(|craft| {
        craft.folder().ok()?;
        let path = output().join(format!("{}.nova", craft.name));
        path.is_file().then_some(path)
    })
}

/// Scarica un archivio, se manca o non è quello atteso, e lo apre in `folder`.
pub(crate) fn unpack(url: &str, archive: &Path, sha256: &str, folder: &Path) -> Result<(), Error> {
    fs::create_dir_all(folder)?;
    if !archive.is_file() || limine::sha256(archive)? != sha256 {
        eprintln!("Scarico {url}");
        limine::download(url, archive)?;
        limine::verify(archive, sha256)?;
    }
    image::execute(
        Command::new("tar")
            .args(["--extract", "--no-same-owner", "--file"])
            .arg(archive)
            .arg("--directory")
            .arg(folder),
    )
}

/// Senza `path` si usa la chiave di prova.
pub(crate) fn create(name: &str, path: Option<&Path>) -> Result<(), Error> {
    let craft = find(name)?;
    let key = path.map_or_else(|| Ok(volume::system_key()), read_key)?;
    if path.is_some() && key.public() == volume::system_key().public() {
        return Err("la chiave di prova non può firmare un pacchetto da pubblicare".into());
    }
    let output = output();
    fs::create_dir_all(&output)?;
    let original = craft.download(&output)?;

    let folder = output.join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    let system = folder.join(nova_app_manifest::ROOT);
    for path in ["lib64", "usr/share/vulkan/icd.d", "usr/share/X11"] {
        fs::create_dir_all(system.join(path))?;
    }
    let program = folder.join(nova_app_manifest::PROGRAM);
    fs::copy(original.join("bin").join(name), &program)?;
    for library in LOADED {
        let path = linux::library(library);
        if !path.is_file() {
            return Err(format!(
                "{} assente. Installare mesa-vulkan-drivers, libvulkan1, libwayland-client0, \
                 libwayland-cursor0 e libxkbcommon0",
                path.display()
            )
            .into());
        }
    }
    let mut sources: Vec<PathBuf> = LOADED.map(linux::library).into();
    sources.push(program);
    linux::copy_libraries(&sources, &system)?;
    let libraries = system.join("lib/x86_64-linux-gnu");
    for library in LOADED {
        fs::copy(linux::library(library), libraries.join(library))?;
    }
    let keyboard = Path::new("/").join(KEYBOARD);
    if !keyboard.is_dir() {
        return Err(format!("{} assente. Installare xkb-data", keyboard.display()).into());
    }
    image::execute(
        // Un pacchetto non contiene collegamenti.
        Command::new("cp")
            .args(["--recursive", "--dereference"])
            .arg(keyboard)
            .arg(system.join("usr/share/X11")),
    )?;
    fs::write(
        system.join(DRIVERS),
        format!(
            "{{\"file_format_version\": \"1.0.0\", \"ICD\": {{\"api_version\": \"1.3.0\", \
             \"library_path\": \"/lib/x86_64-linux-gnu/{DRIVER}\"}}}}\n"
        ),
    )?;
    let text = licenses(&original.join("share/doc").join(name), &libraries)?;
    write(&folder.join("licenze.txt"), text.as_bytes())?;
    fs::write(folder.join(nova_app_manifest::FILE), craft.manifest())?;

    let target = output.join(format!("{name}.nova"));
    package::write(&folder, &key, &target)?;
    package::seal(&folder, &key)?;
    println!("{}: {} byte", target.display(), target.metadata()?.len());
    if path.is_none() {
        println!("Firmato con la chiave di prova, che chiunque conosce: non va pubblicato.");
    }
    Ok(())
}

/// I file di una cartella e delle sue sottocartelle.
fn list(folder: &Path, files: &mut Vec<PathBuf>) -> Result<(), Error> {
    for file in fs::read_dir(folder)? {
        let path = file?.path();
        if path.is_dir() {
            list(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// Condizioni dell'applicazione, di ciò che contiene e delle librerie di Ubuntu.
fn licenses(original: &Path, libraries: &Path) -> Result<String, Error> {
    let mut text = String::new();
    let mut files = Vec::new();
    list(original, &mut files)?;
    files.sort();
    for file in files {
        // Le istruzioni per l'uso non sono condizioni.
        let name = file.strip_prefix(original)?;
        if name != Path::new("README.md") {
            add(&mut text, &file, name)?;
        }
    }
    let mut packages = BTreeSet::new();
    for file in fs::read_dir(libraries)? {
        let name = file?.file_name();
        packages.insert(owner(&format!(
            "*/x86_64-linux-gnu/{}",
            name.to_string_lossy()
        ))?);
    }
    packages.insert(owner(&format!("/{KEYBOARD}/rules/evdev"))?);
    println!("Pacchetti di Ubuntu: {packages:?}");
    for (name, version) in packages {
        let path = Path::new("/usr/share/doc").join(&name).join("copyright");
        add(&mut text, &path, Path::new(&format!("{name} {version}")))?;
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use nova_app_manifest::{Manifest, Platform};

    use super::*;

    #[test]
    fn manifests_are_valid() {
        for craft in &CRAFTS {
            let manifest = Manifest::parse(&craft.manifest()).unwrap();
            assert_eq!(manifest.name, craft.name);
            assert_eq!(manifest.platform, Platform::Linux);
            assert_eq!(manifest.memory, Some(craft.memory));
            assert!(manifest.opens_windows);
        }
    }
}

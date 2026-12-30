//! Pacchetto di NOVA Browser: la finestra, e il motore con Servo, le librerie di Ubuntu che usa e i caratteri. Non fa
//! parte del sistema: chi lo vuole lo installa a parte.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use nova_sdk::project::copy_folder;

use crate::architecture::Architecture;
use crate::package::{self, read_key};
use crate::release::{add, add_libraries, write};
use crate::screen::{self, Screenshot};
use crate::{Error, cargo, dependencies, image, linux, progress, std_library, volume};

/// Identificatore del pacchetto.
pub(crate) const NAME: &str = "nova-browser";
/// Cartella del motore nel pacchetto. La conosce anche `browser/nova-browser`, `engine.rs`.
pub(crate) const ENGINE: &str = "motore";
const EXECUTABLE: &str = "nova-engine";
/// Libreria del motore troppo grande per tenerne una copia nel repository, dove c'è solo la nostra modifica.
const CORRECTED: &str = "servo-script-0.9.0";
const CORRECTION: &str = "third_party/patches/servo-script-0001-fogli-e-icone.patch";
/// Caratteri del sistema, per gli alfabeti che mancano ai successivi.
const FONTS: &str = "graphics/nova-renderer/assets";
/// Caratteri di Ubuntu. Servo non usa gli altri pesi dei caratteri variabili, come quelli del sistema: il grassetto
/// resterebbe normale.
const UBUNTU_FONTS: [(&str, &[&str]); 2] = [
    (
        "/usr/share/fonts/opentype/inter",
        &[
            "Inter-Regular.otf",
            "Inter-Bold.otf",
            "Inter-Italic.otf",
            "Inter-BoldItalic.otf",
        ],
    ),
    (
        "/usr/share/fonts/truetype/dejavu",
        &[
            "DejaVuSerif.ttf",
            "DejaVuSerif-Bold.ttf",
            "DejaVuSansMono.ttf",
            "DejaVuSansMono-Bold.ttf",
        ],
    ),
];
/// Librerie di Mesa e GLVND che il motore carica durante l'esecuzione: disegnano con il processore.
const LOADED: [&str; 3] = ["libEGL.so.1", "libEGL_mesa.so.0", "libGLESv2.so.2"];
/// Dimensione della pagina, come in `browser/nova-engine-test`, `pages.rs`.
const WIDTH: usize = 640;
const HEIGHT: usize = 480;
/// I due processori possono arrotondare in modo diverso i bordi delle lettere e le sfumature.
const MAXIMUM_GAP: u8 = 24;
const MAXIMUM_DIFFERENT: usize = 200;
/// Dice alla prima delle precedenti di usare la seconda.
const VENDOR: &str = "usr/share/glvnd/egl_vendor.d/50_mesa.json";
/// Servo li pretende per avviarsi, anche se senza rete non li usa.
const CERTIFICATES: &str = "etc/ssl/certs/ca-certificates.crt";
/// Solo quelli di Mozilla: sul computer se ne possono aggiungere altri.
const MOZILLA: &str = "/usr/share/ca-certificates/mozilla";
/// Cartella in cui il motore cerca l'elenco dei caratteri.
const FONT_LIST: &str = "/tmp/caratteri";
const FONT_SETTINGS: &str = r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "fonts.dtd">
<fontconfig>
  <dir>/usr/share/fonts</dir>
  <cachedir>/tmp/caratteri</cachedir>
  <alias><family>sans-serif</family><prefer><family>Inter</family></prefer></alias>
  <alias><family>serif</family><prefer><family>DejaVu Serif</family></prefer></alias>
  <alias><family>monospace</family><prefer><family>DejaVu Sans Mono</family></prefer></alias>
  <match target="pattern">
    <edit name="family" mode="append"><string>Inter</string></edit>
  </match>
</fontconfig>
"#;
fn output() -> PathBuf {
    progress::root().join("target/nova/motore")
}

/// Cartella dell'applicazione installata, preparata da [`create`].
pub(crate) fn folder() -> Result<PathBuf, Error> {
    let folder = output().join(NAME);
    if folder.join(nova_app_manifest::SEAL).exists() {
        return Ok(folder);
    }
    Err("NOVA Browser non è pronto: cargo nova engine --test".into())
}

pub(crate) fn manifest() -> Result<String, Error> {
    let path = progress::root().join("browser/nova-browser/applicazione.txt");
    Ok(fs::read_to_string(path)?)
}

/// Il motore del pacchetto, da eseguire su Linux, e le impostazioni dei suoi caratteri, scritte in `settings`.
pub(crate) fn reference(settings: &Path) -> Result<(PathBuf, PathBuf), Error> {
    let folder = folder()?.join(ENGINE);
    let shared = folder.join("usr/share/fonts");
    let text = FONT_SETTINGS.replace("/usr/share/fonts", &shared.to_string_lossy());
    fs::write(settings, text)?;
    Ok((folder.join("usr/bin").join(EXECUTABLE), settings.into()))
}

/// Confronta la prima pagina della prova, in RGBA, con quella che lo stesso motore disegna su Linux. Le conserva accanto a
/// `output`, da guardare.
pub(crate) fn check_image(image: &[u8], output: &Path) -> Result<(), Error> {
    let (program, fonts) = reference(&output.with_extension("caratteri.xml"))?;
    let expected = output.with_extension("rgba");
    image::execute(
        cargo::command()
            .args([
                "run",
                "--quiet",
                "--locked",
                "--package",
                "nova-engine-test",
                "--",
            ])
            .arg(program)
            .arg(&expected)
            .env("FONTCONFIG_FILE", &fonts),
    )?;
    let expected = fs::read(&expected)?;
    if image.len() != expected.len() || image.len() != WIDTH * HEIGHT * 4 {
        return Err("immagine della pagina di dimensioni inattese".into());
    }
    let mut different = 0;
    for (name, image) in [("nova", image), ("linux", &expected)] {
        let pixels = image.as_chunks::<4>().0;
        let pixels = pixels
            .iter()
            .flat_map(|[red, green, blue, _]| [red, green, blue]);
        let shown = Screenshot {
            size: (WIDTH as u32, HEIGHT as u32),
            pixels: pixels.copied().collect(),
        };
        screen::save(&shown, &output.with_extension(format!("{name}.ppm")))?;
    }
    for (found, expected) in image
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<4>().0)
    {
        let is_far = |index: usize| found[index].abs_diff(expected[index]) > MAXIMUM_GAP;
        different += usize::from((0..3).any(is_far));
    }
    println!("Punti diversi da Linux: {different}");
    if different > MAXIMUM_DIFFERENT {
        return Err(format!("la pagina ha {different} punti diversi da quella di Linux").into());
    }
    Ok(())
}

/// Copia modificata di [`CORRECTED`], rifatta solo se la modifica cambia.
fn correct(root: &Path, output: &Path, project: &Path) -> Result<PathBuf, Error> {
    let metadata = cargo::command()
        .args(["metadata", "--format-version", "1", "--locked"])
        .arg("--manifest-path")
        .arg(project)
        .stderr(Stdio::inherit())
        .output()?;
    let metadata = String::from_utf8(metadata.stdout)?;
    let name = format!("/{CORRECTED}/Cargo.toml");
    let original = metadata.split('"').find(|text| text.ends_with(&name));
    let original = Path::new(original.ok_or("manca la libreria da correggere")?);
    let original = original.parent().ok_or("percorso errato")?;

    let folder = output.join("sorgenti");
    let copy = folder.join(CORRECTED);
    let correction = root.join(CORRECTION);
    let expected = fs::read(&correction)?;
    let stamp = folder.join("modifica.patch");
    if fs::read(&stamp).is_ok_and(|applied| applied == expected) {
        return Ok(copy);
    }
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    copy_folder(original, &copy)?;
    std_library::apply(&correction, &copy, &folder)?;
    fs::write(stamp, expected)?;
    Ok(copy)
}

/// Compila Servo la prima volta: richiede quasi un'ora e 15 GB.
/// Senza `path` si usa la chiave di prova.
pub(crate) fn create(path: Option<&Path>) -> Result<(), Error> {
    let key = path.map_or_else(|| Ok(volume::system_key()), read_key)?;
    if path.is_some() && key.public() == volume::system_key().public() {
        return Err("la chiave di prova non può firmare un pacchetto da pubblicare".into());
    }
    let root = progress::root();
    let output = output();
    let build = output.join("compilazione");
    let project = root.join(dependencies::ENGINE).join("Cargo.toml");
    let corrected = correct(&root, &output, &project)?;
    image::execute(
        cargo::command()
            .args(["build", "--release", "--locked", "--config"])
            // Vale al posto della libreria di crates.io, con le stesse dipendenze.
            .arg(format!("paths=[{corrected:?}]"))
            .arg("--manifest-path")
            .arg(&project)
            .arg("--target-dir")
            .arg(&build),
    )?;

    let folder = output.join(NAME);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    let system = folder.join(ENGINE);
    let program = system.join("usr/bin").join(EXECUTABLE);
    for path in [
        "usr/bin",
        "usr/share/fonts",
        "etc/fonts",
        "etc/ssl/certs",
        "lib64",
    ] {
        fs::create_dir_all(system.join(path))?;
    }
    volume::copy_program(&build.join("release").join(EXECUTABLE), &program)?;
    let mut sources: Vec<PathBuf> = LOADED.map(linux::library).into();
    sources.push(program);
    linux::copy_libraries(&sources, &system)?;
    for library in LOADED {
        fs::copy(
            linux::library(library),
            system.join("lib/x86_64-linux-gnu").join(library),
        )?;
    }
    let vendor = system.join(VENDOR);
    fs::create_dir_all(vendor.parent().ok_or("percorso errato")?)?;
    fs::copy(Path::new("/").join(VENDOR), vendor)?;
    for file in fs::read_dir(root.join(FONTS))? {
        let file = file?;
        if file.path().extension().is_some_and(|kind| kind == "ttf") {
            fs::copy(
                file.path(),
                system.join("usr/share/fonts").join(file.file_name()),
            )?;
        }
    }
    for (source, names) in UBUNTU_FONTS {
        for name in names {
            let source = Path::new(source).join(name);
            fs::copy(&source, system.join("usr/share/fonts").join(name)).map_err(|error| {
                format!(
                    "{}: {error}. Servono fonts-inter e fonts-dejavu-core",
                    source.display()
                )
            })?;
        }
    }
    fs::write(system.join(CERTIFICATES), certificates()?)?;
    list_fonts(&system)?;
    write(
        &folder.join("licenze.txt"),
        licenses(&root, &system)?.as_bytes(),
    )?;
    let programs = std_library::programs(Architecture::X86_64)?;
    fs::copy(
        volume::find(&programs, NAME)?,
        folder.join(nova_app_manifest::PROGRAM),
    )?;
    fs::write(folder.join(nova_app_manifest::FILE), manifest()?)?;

    let target = output.join(format!("{NAME}.nova"));
    package::write(&folder, &key, &target)?;
    package::seal(&folder, &key)?;
    println!("{}: {} byte", target.display(), target.metadata()?.len());
    if path.is_none() {
        println!("Firmato con la chiave di prova, che chiunque conosce: non va pubblicato.");
    }
    Ok(())
}

/// Prepara le impostazioni dei caratteri e il loro elenco, che `browser/nova-engine`, `fonts.rs`, completa.
fn list_fonts(system: &Path) -> Result<(), Error> {
    const LIST: &str = "/etc/fonts/elenco";
    let settings = system.join("etc/fonts/fonts.conf");
    fs::write(&settings, FONT_SETTINGS.replace(FONT_LIST, LIST))?;
    let mut sysroot = OsString::from("--sysroot=");
    sysroot.push(system);
    image::execute(Command::new("fc-cache").arg(sysroot).arg("--force"))?;
    fs::write(settings, FONT_SETTINGS)?;
    // Riguarda solo i programmi che fanno copie di sicurezza.
    fs::remove_file(system.join(&LIST[1..]).join("CACHEDIR.TAG"))?;
    Ok(())
}

fn certificates() -> Result<Vec<u8>, Error> {
    let files = fs::read_dir(MOZILLA)?.map(|file| Ok(file?.path()));
    let mut files = files.collect::<Result<Vec<_>, Error>>()?;
    files.sort();
    let mut all = Vec::new();
    for file in files {
        all.extend(fs::read(file)?);
    }
    Ok(all)
}

/// Condizioni di Servo, delle librerie in Rust, di quelle di Ubuntu e dei caratteri.
fn licenses(root: &Path, system: &Path) -> Result<String, Error> {
    let mut text = String::new();
    let missing = add_libraries(&mut text, root, &["graphics", dependencies::ENGINE])?;
    for file in ["OFL.txt", "OFL-arabic.txt", "OFL-hebrew.txt"] {
        let path = Path::new(FONTS).join(file);
        add(&mut text, &root.join(&path), &path)?;
    }
    let mut packages = BTreeSet::new();
    for file in fs::read_dir(system.join("lib/x86_64-linux-gnu"))? {
        let name = file?.file_name();
        packages.insert(owner(&format!(
            "*/x86_64-linux-gnu/{}",
            name.to_string_lossy()
        ))?);
    }
    packages.insert(owner("/usr/sbin/update-ca-certificates")?);
    for (folder, names) in UBUNTU_FONTS {
        packages.insert(owner(&format!("{folder}/{}", names[0]))?);
    }
    println!("Pacchetti di Ubuntu: {packages:?}");
    for (name, version) in packages {
        let path = Path::new("/usr/share/doc").join(&name).join("copyright");
        add(&mut text, &path, Path::new(&format!("{name} {version}")))?;
    }
    if !missing.is_empty() {
        println!("Librerie senza il testo della licenza, da aggiungere a mano: {missing:?}");
    }
    Ok(text)
}

/// Pacchetto di Ubuntu da cui viene un file, e la sua versione.
pub(crate) fn owner(path: &str) -> Result<(String, String), Error> {
    let found = Command::new("dpkg").args(["-S", path]).output()?;
    let found = String::from_utf8(found.stdout)?;
    let package = found
        .lines()
        .find(|line| !line.starts_with("diversion"))
        .and_then(|line| line.split(": ").next())
        .ok_or_else(|| format!("{path}: pacchetto di Ubuntu non trovato"))?;
    let version = Command::new("dpkg-query")
        .args(["--show", "--showformat=${Version}", package])
        .output()?;
    let name = package.split(':').next().unwrap_or(package);
    Ok((name.into(), String::from_utf8(version.stdout)?))
}

//! Il kit per scrivere applicazioni di NOVA OS fuori da questo repository.
//!
//! È una cartella sola, che si può spostare: contiene la libreria standard già compilata, i sorgenti di `nova-app` con le
//! librerie di terze parti che usa e il programma `nova-sdk`. La disposizione è in `nova_sdk::kit`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use nova_sdk::kit::{self, Kit};
use nova_sdk::project::{self, TEMPLATES, copy_folder};

use crate::architecture::Architecture;
use crate::check::wait_for;
use crate::interaction::User;
use crate::screen::save;
use crate::{Error, cargo, image, progress, std_library};

/// Quelle per cui il kit compila.
const ARCHITECTURES: [Architecture; 2] = [Architecture::X86_64, Architecture::Arm64];
/// Workspace da cui vengono le librerie copiate.
const WORKSPACES: [&str; 2] = ["", "graphics"];
const LIBRARY: &str = "graphics/nova-app";
/// Icone, che `nova-icons` include nel programma.
const RESOURCES: [&str; 2] = ["docs/design/icons", "docs/design/branding/logo"];
const GUIDE: &str = "docs/development/kit-applicazioni.md";

pub(crate) fn create(folder: &Path) -> Result<(), Error> {
    let root = progress::root().canonicalize()?;
    fs::create_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let kit = Kit(folder.canonicalize()?);
    let result = fill(&root, &kit);
    if result.is_err() {
        // Un kit incompleto non deve sembrare buono. La cartella è stata creata qui sopra.
        fs::remove_dir_all(&kit.0)?;
    }
    result?;
    println!("Kit pronto in {}", folder.display());
    Ok(())
}

fn fill(root: &Path, kit: &Kit) -> Result<(), Error> {
    let targets = kit.0.join(kit::TARGETS);
    fs::create_dir(&targets)?;
    for architecture in ARCHITECTURES {
        // In ogni libreria i file stanno in una cartella con il nome del target: possono stare insieme.
        let library = std_library::library(root, architecture)?;
        copy_folder(&library, &kit.0.join(kit::SYSROOT))?;
        let target = format!("{}.json", kit::target(architecture.processor()));
        fs::copy(root.join("userland").join(&target), targets.join(&target))?;
    }
    fs::copy(
        root.join("userland/nova-rt/x86_64.ld"),
        targets.join(kit::LINKER_SCRIPT),
    )?;
    copy_libraries(root, &kit.0.join(kit::LIBRARY))?;
    fs::copy(root.join("graphics/Cargo.lock"), kit.0.join(kit::LOCK))?;
    fs::copy(root.join(GUIDE), kit.0.join("LEGGIMI.md"))?;
    vendor(kit)?;

    image::execute(cargo::command().current_dir(root).args([
        "build",
        "--release",
        "--locked",
        "--package",
        kit::TOOL,
    ]))?;
    let tool = format!("{}{}", kit::TOOL, std::env::consts::EXE_SUFFIX);
    fs::copy(root.join("target/release").join(&tool), kit.0.join(&tool))?;
    // Per ultimo: senza, il programma non riconosce il kit.
    let version = Command::new("rustc").arg("-V").output()?;
    let version = String::from_utf8(version.stdout)?;
    let version = version
        .split(' ')
        .nth(1)
        .ok_or("versione di Rust sconosciuta")?;
    fs::write(kit.0.join(kit::RUST), format!("{version}\n"))?;
    Ok(())
}

/// Copia `nova-app` e ciò che usa, nella stessa disposizione.
fn copy_libraries(root: &Path, output: &Path) -> Result<(), Error> {
    let tree = cargo::command()
        .current_dir(root.join(LIBRARY))
        .args(["tree", "--locked", "--target", "all", "--prefix", "none"])
        .args(["--edges", "normal,build", "--format", "{p}"])
        .output()?;
    if !tree.status.success() {
        return Err(String::from_utf8_lossy(&tree.stderr).into());
    }
    let libraries = local_libraries(&String::from_utf8(tree.stdout)?, root);
    for library in &libraries {
        copy_folder(&root.join(library), &output.join(library))?;
    }
    for folder in RESOURCES {
        copy_folder(&root.join(folder), &output.join(folder))?;
    }
    for workspace in WORKSPACES {
        let manifest = fs::read_to_string(root.join(workspace).join("Cargo.toml"))?;
        let members = libraries.iter().filter_map(|library| {
            let belongs = library.starts_with("graphics") == (workspace == "graphics");
            let library = library.strip_prefix(workspace).ok()?.to_str()?;
            belongs.then(|| format!("\"{}\"", library.replace('\\', "/")))
        });
        let members: Vec<_> = members.collect();
        let manifest = with_members(&manifest, &members.join(", "))
            .ok_or("workspace senza elenco dei membri")?;
        fs::write(output.join(workspace).join("Cargo.toml"), manifest)?;
    }
    Ok(())
}

/// Cartelle delle librerie di questo repository, nell'elenco di `cargo tree`.
fn local_libraries(tree: &str, root: &Path) -> Vec<PathBuf> {
    let mut libraries: Vec<PathBuf> = tree
        .lines()
        .filter_map(|line| {
            let (_, path) = line.split_once(" (")?;
            let (path, _) = path.split_once(')')?;
            Some(Path::new(path).strip_prefix(root).ok()?.into())
        })
        .collect();
    libraries.sort();
    libraries.dedup();
    libraries
}

/// Il file di un workspace con altri membri, e senza le sostituzioni di librerie: valgono solo per i programmi di questo
/// repository.
fn with_members(manifest: &str, members: &str) -> Option<String> {
    const START: &str = "\nmembers = [";
    let (before, rest) = manifest.split_once(START)?;
    let (_, after) = rest.split_once(']')?;
    let after = after
        .split_once("\n[patch.")
        .map_or(after, |(after, _)| after);
    Some(format!("{before}{START}{members}]{after}"))
}

/// Raccoglie le librerie di terze parti per ogni modello, con le versioni già in uso.
fn vendor(kit: &Kit) -> Result<(), Error> {
    let [template, ..] = &TEMPLATES;
    let project = kit.0.join("prova");
    project::create(kit, &project, template)?;
    // Toglie dall'elenco ciò che `nova-app` non usa.
    image::execute(
        cargo::command()
            .current_dir(&project)
            .args(["metadata", "--format-version", "1"])
            .stdout(std::process::Stdio::null()),
    )?;
    image::execute(
        cargo::command()
            .current_dir(&project)
            .args(["vendor", "--quiet", "--locked"])
            .arg(kit.0.join(kit::VENDOR))
            .stdout(std::process::Stdio::null()),
    )?;
    let lock = fs::read_to_string(project.join(kit::LOCK))?;
    // Il progetto di prova non riguarda gli altri.
    let packages = lock.split("[[package]]\n");
    let packages: Vec<_> = packages
        .filter(|package| !package.starts_with("name = \"prova\"\n"))
        .collect();
    fs::write(kit.0.join(kit::LOCK), packages.join("[[package]]\n"))?;
    fs::remove_dir_all(project)?;
    Ok(())
}

/// Applicazioni dello scenario `kit`, ognuna con il proprio modello. I nomi sono anche in userland/nova-packages-test,
/// `desktop.rs`.
pub(crate) const COUNTER: &str = "contatore";
pub(crate) const RECORDER: &str = "registratore";
const COLORS: &str = "colori";
const WORDS: &str = "conta-parole";
const TEXT: &str = "parole";
const QUESTIONS: &str = "domande";
const EXAMPLES: [(&str, &str); 6] = [
    (COUNTER, "finestra"),
    (RECORDER, "suono"),
    (COLORS, "schermo"),
    (WORDS, "servizio"),
    (TEXT, "cliente"),
    (QUESTIONS, "domanda"),
];

/// Fa ciò che farebbe chi riceve il kit: crea dei progetti dai modelli, ne esegue le prove e li impacchetta in `output`,
/// senza rete. Usa soltanto il programma e i file del kit.
pub(crate) fn create_packages(
    directory: &Path,
    output: &Path,
    architecture: Architecture,
) -> Result<(), Error> {
    let root = progress::root().canonicalize()?;
    // La cartella ha i nomi delle librerie standard: se cambiano, Cargo non riusa ciò che dipendeva dalle precedenti.
    let mut version = String::new();
    for architecture in ARCHITECTURES {
        let library = std_library::library(&root, architecture)?;
        let name = library.file_name().and_then(|name| name.to_str());
        version += name.ok_or("libreria senza nome")?;
    }
    let shared = root.join("target/nova/kit");
    let folder = shared.join(version);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    fs::create_dir_all(&shared)?;
    create(&folder)?;
    let key = directory.join("firma");
    let tool = |arguments: &[&Path]| {
        image::execute(
            Command::new(folder.join(kit::TOOL))
                .current_dir(directory)
                // Le compilazioni sono lente: le librerie già pronte restano tra una prova e l'altra.
                .env("CARGO_TARGET_DIR", shared.join("compilazione"))
                .args(arguments),
        )
    };
    tool(&["key".as_ref(), &key])?;
    let [template_option, key_option, output_option, processor_option] =
        ["--template", "--key", "--output", "--processor"].map(Path::new);
    let processor = architecture.processor().name();
    for (name, template) in EXAMPLES {
        let project = directory.join(name);
        let package = output.join(format!("{name}.nova"));
        tool(&["new".as_ref(), &project, template_option, template.as_ref()])?;
        tool(&["test".as_ref(), &project])?;
        tool(&[
            "package".as_ref(),
            &project,
            key_option,
            &key,
            output_option,
            &package,
            processor_option,
            processor.as_ref(),
        ])?;
    }
    Ok(())
}

/// Usa le finestre con la tastiera.
pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    use_windows(
        directory,
        log,
        end,
        "Risposta completa. Può contenere errori",
    )
}

/// Come [`check`], su ARM64: il programma dei modelli linguistici non c'è, e l'applicazione lo dice.
pub(crate) fn check_arm64(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    use_windows(
        directory,
        log,
        end,
        "Domanda non riuscita: il servizio non risponde",
    )
}

fn use_windows(directory: &Path, log: &Path, end: Instant, answer: &str) -> Result<(), Error> {
    // Prima QEMU può non essere ancora pronto.
    wait_for(log, "Pacchetti del kit installati", end)?;
    let mut user = User::connect("kit", directory, log, end)?;
    // Il contatore: due pressioni al primo avvio, una al secondo.
    for (number, presses) in [(1, 2), (2, 1)] {
        open(&mut user, number)?;
        for _ in 0..presses {
            user.keys(&["spc"])?;
        }
        close(&mut user, number)?;
    }
    // Il registratore, prima senza il permesso.
    open(&mut user, 3)?;
    change(&mut user, "spc")?;
    user.wait("Consenti il microfono nelle Impostazioni: manca il permesso")?;
    close(&mut user, 3)?;
    open(&mut user, 4)?;
    user.keys(&["spc"])?;
    // Il microfono di QEMU è più veloce di uno vero: bastano pochi decimi per alcuni secondi di suono.
    thread::sleep(Duration::from_millis(500));
    change(&mut user, "spc")?;
    change(&mut user, "tab")?;
    let before = user.photo()?;
    change(&mut user, "spc")?;
    // Alla fine del suono i pulsanti tornano com'erano.
    while user.photo()? != before {
        if Instant::now() >= end {
            return Err("il suono non finisce".into());
        }
        thread::sleep(Duration::from_millis(200));
    }
    close(&mut user, 4)?;
    // I colori, prima senza il permesso.
    open(&mut user, 5)?;
    change(&mut user, "spc")?;
    user.wait("Consenti di leggere lo schermo nelle Impostazioni")?;
    close(&mut user, 5)?;
    open(&mut user, 6)?;
    change(&mut user, "spc")?;
    // L'avviso che un'applicazione ha letto lo schermo dura 3 secondi.
    thread::sleep(Duration::from_secs(4));
    change(&mut user, "tab")?;
    change(&mut user, "spc")?;
    change(&mut user, "tab")?;
    let before = user.photo()?;
    user.keys(&["ctrl", "v"])?;
    while user.photo()? == before {
        if Instant::now() >= end {
            return Err("gli appunti non arrivano nel campo".into());
        }
        thread::sleep(Duration::from_millis(50));
    }
    close(&mut user, 6)?;
    // Le domande, prima senza il permesso. La prima parte della finestra è il campo.
    for (number, result) in [
        (
            7,
            "Consenti di usare l'intelligenza artificiale nelle Impostazioni",
        ),
        (8, answer),
    ] {
        open(&mut user, number)?;
        change(&mut user, "c")?;
        change(&mut user, "ret")?;
        user.wait(result)?;
        close(&mut user, number)?;
    }
    // Un testo contato dal servizio. Il numero dei testi cambia ogni volta: un errore invece resterebbe uguale.
    for number in [9, 10] {
        open(&mut user, number)?;
        for key in ["n", "spc", "o", "tab"] {
            change(&mut user, key)?;
        }
        for _ in 0..number - 7 {
            change(&mut user, "spc")?;
        }
        close(&mut user, number)?;
    }
    Ok(())
}

/// Attende una finestra e ne sceglie il primo pulsante.
fn open(user: &mut User<'_>, number: usize) -> Result<(), Error> {
    user.wait_count("Applicazione del kit avviata", number)?;
    user.see_window()?;
    change(user, "tab")
}

/// Preme un tasto e attende che la finestra cambi.
fn change(user: &mut User<'_>, key: &str) -> Result<(), Error> {
    let before = user.photo()?;
    user.keys(&[key])?;
    while user.photo()? == before {
        if Instant::now() >= user.limit() {
            return Err(format!("la finestra non reagisce al tasto {key}").into());
        }
        thread::sleep(Duration::from_millis(50));
    }
    user.see_window()
}

fn close(user: &mut User<'_>, number: usize) -> Result<(), Error> {
    user.see_window()?;
    save(&user.photo()?, &user.output(&format!("avvio-{number}")))?;
    let closed = user.keys(&["alt", "f4"]);
    // Dopo l'ultima finestra la macchina può spegnersi prima che QEMU risponda: conta il messaggio.
    if number < 10 {
        closed?;
    }
    user.wait_count("Applicazione del kit chiusa", number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_libraries_are_copied() {
        let tree = "nova-app v0.1.0 (/n/graphics/nova-app)\n\
                    nova-rt v0.0.0 (/n/userland/nova-rt)\n\
                    serde_derive v1.0.0 (proc-macro)\n\
                    vello v1.0.0\n\
                    nova-rt v0.0.0 (/n/userland/nova-rt) (*)\n";
        assert_eq!(
            local_libraries(tree, Path::new("/n")),
            [
                Path::new("graphics/nova-app"),
                Path::new("userland/nova-rt")
            ]
        );
    }

    #[test]
    fn a_workspace_keeps_only_the_copied_libraries() {
        let manifest =
            "[workspace]\nmembers = [\n  \"a\",\n]\nresolver = \"3\"\n\n[patch.crates-io]\nx = 1\n";
        assert_eq!(
            with_members(manifest, "\"b\"").unwrap(),
            "[workspace]\nmembers = [\"b\"]\nresolver = \"3\"\n"
        );
        assert_eq!(with_members("[package]\n", ""), None);
    }
}

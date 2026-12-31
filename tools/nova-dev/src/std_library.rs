//! Libreria standard di Rust per i programmi di NOVA OS.
//!
//! Parte dai sorgenti distribuiti con la toolchain, vi applica `third_party/rust-std` e compila il
//! risultato in `target/nova/std`. Rust non distribuisce questa libreria già pronta per il nostro
//! sistema: finché è così servono funzioni riservate del compilatore, attivate solo qui.

use std::fs;
use std::hash::{DefaultHasher, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use nova_abi::MAX_PROGRAM;
use nova_sdk::project::copy_folder;

use crate::architecture::Architecture;
use crate::{Error, cargo, image, volume};

/// Programmi che la usano: cartella, nome dell'eseguibile e del file sul disco di prova.
/// Comandi per i file della shell.
const COMMANDS_DIRECTORY: &str = "terminal/nova-commands";

const PROGRAMS: [(&str, &str, &str); 62] = [
    ("browser/nova-browser", "nova-browser", "nova-browser"),
    ("userland/nova-std-test", "nova-std-test", "prova"),
    (
        "userland/nova-backup-test",
        "nova-backup-test",
        "prova-copie",
    ),
    (
        "userland/nova-backup-test",
        "nova-automatic-backup-test",
        "prova-copie-automatiche",
    ),
    ("storage/nova-backup-agent", "nova-backup-agent", "copie"),
    (
        "services/nova-update-search",
        "nova-update-search",
        "ricerca-aggiornamenti",
    ),
    (
        "storage/nova-disk-repair",
        "nova-disk-repair",
        "riparazione-dischi",
    ),
    (
        "intelligence/nova-intelligence",
        "nova-intelligence",
        "intelligenza",
    ),
    (
        "userland/nova-disk-repair-test",
        "nova-disk-repair-test",
        "prova-riparazione",
    ),
    ("userland/nova-wifi-test", "nova-wifi-test", "prova-wifi"),
    ("userland/nova-vpn-test", "nova-vpn-test", "prova-vpn"),
    (
        "userland/nova-vpn-test",
        "nova-faulty-vpn-service",
        "guasto-vpn",
    ),
    ("userland/nova-session", "nova-session", "sessione"),
    (
        "userland/nova-identity-test",
        "nova-identity-test",
        "prova-identita",
    ),
    (
        "userland/nova-permissions-test",
        "nova-permissions-test",
        "prova-permessi",
    ),
    (
        "userland/nova-permissions-test",
        "nova-sound-fault-test",
        "prova-guasto-audio",
    ),
    (
        "userland/nova-packages-test",
        "nova-packages-test",
        "prova-pacchetti",
    ),
    (
        "userland/nova-windows-test",
        "nova-windows-test",
        "prova-finestre",
    ),
    (
        "userland/nova-windows-test",
        "nova-interaction-test",
        "prova-interazione",
    ),
    (
        "userland/nova-windows-test",
        "nova-cards-test",
        "prova-schede",
    ),
    (
        "userland/nova-windows-test",
        "nova-sharing-test",
        "prova-condivisione",
    ),
    (
        "userland/nova-windows-test",
        "nova-timing-test",
        "prova-tempi",
    ),
    (
        "browser/nova-engine-test",
        "nova-engine-test",
        "prova-motore",
    ),
    ("graphics/nova-ui-test", "nova-ui-test", "prova-componenti"),
    (
        "graphics/nova-ui-test",
        "nova-preferences-test",
        "prova-preferenze",
    ),
    (
        "graphics/nova-ui-test",
        "nova-writings-test",
        "prova-scritture",
    ),
    (
        "graphics/nova-desktop",
        "nova-desktop",
        "scrivania-di-sistema",
    ),
    (
        "graphics/nova-desktop-test",
        "nova-desktop-test",
        "prova-scrivania",
    ),
    (
        "graphics/nova-desktop-test",
        "nova-login-test",
        "prova-accesso",
    ),
    (
        "graphics/nova-desktop-test",
        "nova-setup-test",
        "prova-installazione",
    ),
    ("graphics/nova-login", "nova-login", "accesso-di-sistema"),
    ("graphics/nova-setup", "nova-setup", "assistente"),
    (
        "graphics/nova-file-chooser",
        "nova-file-chooser",
        "scelta-file",
    ),
    (
        "graphics/nova-assistant",
        "nova-assistant",
        "nova-assistant",
    ),
    (
        "graphics/nova-password-chooser",
        "nova-password-chooser",
        "scelta-password",
    ),
    ("graphics/rusty-disks", "rusty-disks", "rustydisks"),
    ("graphics/rusty-files", "rusty-files", "rustyfiles"),
    ("graphics/rusty-monitor", "rusty-monitor", "rustymonitor"),
    ("graphics/rusty-photos", "rusty-photos", "rustyphotos"),
    ("graphics/rusty-security", "rusty-security", "rustysecurity"),
    ("graphics/rusty-shot", "rusty-shot", "rustyshot"),
    ("graphics/rusty-store", "rusty-store", "rustystore"),
    ("graphics/rusty-vault", "rusty-vault", "rustyvault"),
    ("graphics/rusty-settings", "rusty-settings", "impostazioni"),
    ("graphics/rusty-terminal", "rusty-terminal", "terminale"),
    ("graphics/prototype", "nova-ui-prototype", "grafica"),
    ("third_party/hexyl", "hexyl", "hexyl"),
    (volume::SHELL_DIRECTORY, "brush", "brush"),
    (COMMANDS_DIRECTORY, "cat", "cat"),
    (COMMANDS_DIRECTORY, "cp", "cp"),
    (COMMANDS_DIRECTORY, "date", "date"),
    (COMMANDS_DIRECTORY, "head", "head"),
    (COMMANDS_DIRECTORY, "ls", "ls"),
    (COMMANDS_DIRECTORY, "mkdir", "mkdir"),
    (COMMANDS_DIRECTORY, "mv", "mv"),
    (COMMANDS_DIRECTORY, "rm", "rm"),
    (COMMANDS_DIRECTORY, "rmdir", "rmdir"),
    (COMMANDS_DIRECTORY, "sleep", "sleep"),
    (COMMANDS_DIRECTORY, "sort", "sort"),
    (COMMANDS_DIRECTORY, "tail", "tail"),
    (COMMANDS_DIRECTORY, "touch", "touch"),
    (COMMANDS_DIRECTORY, "wc", "wc"),
];

/// Servizi che ne hanno bisogno: cartella ed eseguibile. Quello grafico la richiede solo per essere compilato.
const SERVICES: [(&str, &str); 6] = [
    ("graphics/nova-graphics-server", GRAPHICS_SERVER),
    (VOICE_DIRECTORY, VOICE),
    ("network/nova-vpn-service", VPN),
    ("network/nova-wifi-service", WIFI),
    ("services/nova-network-time", NETWORK_TIME),
    ("network/nova-encrypted-names", ENCRYPTED_NAMES),
];
/// Il supporto di installazione e la voce naturale esistono solo per questa architettura.
/// Percentuale della dimensione massima oltre la quale conviene accorgersene.
const NEAR_LIMIT: u64 = 90;
const MEDIUM: Architecture = Architecture::X86_64;
const NETWORK_TIME: &str = "nova-network-time";
const ENCRYPTED_NAMES: &str = "nova-encrypted-names";
const WIFI: &str = "nova-wifi-service";
const VPN: &str = "nova-vpn-service";
const GRAPHICS_SERVER: &str = "nova-graphics-server";
const VOICE: &str = "nova-voice";
const MEDIUM_VOICE: &str = "nova-voice-medium";
const MODEL_RUNNER: &str = "nova-model-runner";
pub(crate) const MODEL_RUNNER_DIRECTORY: &str = "intelligence/nova-model-runner";
const NATURAL_VOICE: &str = "nova-natural-voice";
pub(crate) const NATURAL_VOICE_DIRECTORY: &str = "voice/nova-natural-voice";
/// Istruzioni di cui la voce naturale ha bisogno per stare al passo. Chi la avvia controlla che il processore le abbia.
pub(crate) const NATURAL_VOICE_PROCESSOR: &str = "-Ctarget-cpu=x86-64-v3";
pub(crate) const VOICE_DIRECTORY: &str = "voice/nova-voice";

/// Il servizio grafico, compilato da [`programs`].
pub(crate) fn graphics_server(architecture: Architecture) -> PathBuf {
    service(architecture, GRAPHICS_SERVER)
}

/// La voce del lettore dello schermo, compilata da [`programs`].
pub(crate) fn voice(architecture: Architecture) -> PathBuf {
    service(architecture, VOICE)
}

/// Il servizio della VPN, compilato da [`programs`].
pub(crate) fn vpn(architecture: Architecture) -> PathBuf {
    service(architecture, VPN)
}

/// Il servizio Wi-Fi, compilato da [`programs`].
pub(crate) fn wifi(architecture: Architecture) -> PathBuf {
    service(architecture, WIFI)
}

/// Il servizio che chiede l'ora alla rete, compilato da [`programs`].
pub(crate) fn network_time(architecture: Architecture) -> PathBuf {
    service(architecture, NETWORK_TIME)
}

/// Il servizio che traduce i nomi con un server cifrato, compilato da [`programs`].
pub(crate) fn encrypted_names(architecture: Architecture) -> PathBuf {
    service(architecture, ENCRYPTED_NAMES)
}

fn service(architecture: Architecture, name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.join("target/nova/programmi")
        .join(architecture.application_target())
        .join("release")
        .join(name)
}

/// Compila la libreria, se qualcosa è cambiato, e i programmi. Ne restituisce nomi e percorsi.
pub(crate) fn programs(architecture: Architecture) -> Result<Vec<(&'static str, PathBuf)>, Error> {
    let root = root()?;
    let output = root.join("target/nova/programmi");
    let mut compile = compiler(&root, &output, architecture)?;
    // Uno alla volta: quelli di terze parti hanno versioni bloccate e opzioni proprie.
    let mut programs = Vec::from(PROGRAMS.map(|(directory, _, _)| directory));
    programs.dedup();
    let services = SERVICES.map(|(directory, _)| directory);
    for directory in programs.into_iter().chain(services) {
        image::execute(compile.current_dir(root.join(directory)))?;
    }
    let directory = output
        .join(architecture.application_target())
        .join("release");
    let programs = PROGRAMS.map(|(_, executable, name)| (name, directory.join(executable)));
    for (name, path) in &programs {
        if let Some(warning) = check_size(name, path.metadata()?.len())? {
            eprintln!("{warning}");
        }
    }
    Ok(programs.into())
}

/// Il kernel non avvia un programma troppo grande: qui si vede prima di provarlo, e un avviso arriva prima ancora.
fn check_size(name: &str, bytes: u64) -> Result<Option<String>, Error> {
    let share = bytes * 100 / MAX_PROGRAM;
    if bytes > MAX_PROGRAM {
        return Err(
            format!("{name}: {bytes} byte, il kernel ne accetta al massimo {MAX_PROGRAM}").into(),
        );
    }
    Ok((share >= NEAR_LIMIT).then(|| {
        format!("avviso: {name} occupa {bytes} byte, il {share}% di quanto il kernel accetta")
    }))
}

/// Compila la voce per il supporto di installazione, che contiene i propri dati.
pub(crate) fn medium_voice(architecture: Architecture) -> Result<PathBuf, Error> {
    let root = root()?;
    let data = root.join("target/nova/dati-voce");
    let path = data.to_str().ok_or("percorso non valido")?;
    volume::voice_example("dati", &[path])?;
    let mut compile = compiler(&root, &root.join("target/nova/programmi"), architecture)?;
    compile
        .args(["--features", "supporto", "--bin", MEDIUM_VOICE])
        .env("NOVA_VOCE", &data)
        .current_dir(root.join(VOICE_DIRECTORY));
    image::execute(&mut compile)?;
    Ok(service(architecture, MEDIUM_VOICE))
}

/// Compila la voce naturale, con una cartella propria perché usa istruzioni che gli altri programmi non possono usare.
pub(crate) fn natural_voice() -> Result<PathBuf, Error> {
    let root = root()?;
    let output = root.join("target/nova/voce-naturale");
    let mut compile = compiler_with(&root, &output, MEDIUM, &[NATURAL_VOICE_PROCESSOR])?;
    compile
        .args(["--bin", NATURAL_VOICE])
        .current_dir(root.join(NATURAL_VOICE_DIRECTORY));
    image::execute(&mut compile)?;
    Ok(output
        .join(MEDIUM.application_target())
        .join("release")
        .join(NATURAL_VOICE))
}

/// Compila il programma che esegue i modelli linguistici, con le stesse istruzioni della voce naturale.
pub(crate) fn model_runner() -> Result<PathBuf, Error> {
    let root = root()?;
    let output = root.join("target/nova/modello");
    let mut compile = compiler_with(&root, &output, MEDIUM, &[NATURAL_VOICE_PROCESSOR])?;
    compile
        .args(["--bin", MODEL_RUNNER])
        .current_dir(root.join(MODEL_RUNNER_DIRECTORY));
    image::execute(&mut compile)?;
    Ok(output
        .join(MEDIUM.application_target())
        .join("release")
        .join(MODEL_RUNNER))
}

fn root() -> Result<PathBuf, Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Ok(root.canonicalize()?)
}

/// `cargo build` per NOVA OS, da eseguire nella cartella di un programma.
fn compiler(root: &Path, output: &Path, architecture: Architecture) -> Result<Command, Error> {
    compiler_with(root, output, architecture, &[])
}

/// Come [`compiler`], con altre opzioni per i soli programmi di NOVA OS.
fn compiler_with(
    root: &Path,
    output: &Path,
    architecture: Architecture,
    options: &[&str],
) -> Result<Command, Error> {
    let target = architecture.application_target();
    let sysroot = library(root, architecture)?;
    // Un elenco vuoto di funzioni ammesse tiene i programmi sul Rust stabile.
    let flags = [
        cargo::without_local_paths()?.join(" "),
        "-Zunstable-options".into(),
        "-Zallow-features=".into(),
        format!("--sysroot={}", sysroot.display()),
        format!("-Clink-arg=-T{}/userland/nova-rt/x86_64.ld", root.display()),
        "-Cstrip=symbols".into(),
        // Chi usa `getrandom` riceve i numeri casuali da userland/nova-getrandom.
        "--cfg=getrandom_backend=\"custom\"".into(),
        options.join(" "),
    ];
    // Riguardano solo i programmi, non ciò che Cargo esegue durante la compilazione.
    let name = format!(
        "CARGO_TARGET_{}_RUSTFLAGS",
        target.to_uppercase().replace('-', "_")
    );
    let mut command = cargo_for_nova(root);
    command
        .args(["build", "--release", "--locked", "--target", target])
        .arg("--target-dir")
        .arg(output)
        .env(&name, flags.join(" "));
    Ok(command)
}

fn cargo_for_nova(root: &Path) -> Command {
    let mut command = cargo::command();
    command
        .env("RUSTC_BOOTSTRAP", "1")
        .env("RUST_TARGET_PATH", root.join("userland"))
        // Avrebbero la precedenza sulle opzioni indicate qui.
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS");
    command
}

/// Cartella da indicare al compilatore con `--sysroot`.
pub(crate) fn library(root: &Path, architecture: Architecture) -> Result<PathBuf, Error> {
    let target = architecture.application_target();
    let output = root.join("target/nova").join(match architecture {
        Architecture::X86_64 => "std",
        Architecture::Arm64 => "std-arm64",
    });
    let source = output.join("library");
    prepare(root, &output, &source, target)?;

    let messages = cargo_for_nova(root)
        .current_dir(&source)
        .args(["build", "--release", "--offline", "--quiet"])
        .args(["--manifest-path", "sysroot/Cargo.toml"])
        .args([
            "--no-default-features",
            "--features",
            "compiler-builtins-mem",
        ])
        .args([
            "--target",
            target,
            "--message-format",
            "json-render-diagnostics",
        ])
        .arg("--target-dir")
        .arg(output.join("build"))
        // Come nella compilazione ufficiale: rende riservato ciò che non è dichiarato stabile e
        // include il codice intermedio, richiesto dai programmi compilati con `lto`.
        .env(
            "RUSTFLAGS",
            format!(
                "-Zforce-unstable-if-unmarked -Zunstable-options -Cembed-bitcode=yes {}",
                cargo::without_local_paths()?.join(" ")
            ),
        )
        // Gli avvisi riguardano il codice di Rust, non il nostro.
        .env("CARGO_BUILD_WARNINGS", "allow")
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("impossibile avviare cargo: {error}"))?;
    if !messages.status.success() {
        return Err(format!("libreria standard non compilata ({})", messages.status).into());
    }
    assemble(
        &output,
        &rlibs(&String::from_utf8(messages.stdout)?),
        target,
    )
}

/// Crea la copia modificata dei sorgenti, se manca o se è cambiato ciò da cui deriva.
fn prepare(root: &Path, output: &Path, source: &Path, target: &str) -> Result<(), Error> {
    let changes = root.join("third_party/rust-std");
    let rustc = |argument: &str| -> Result<String, Error> {
        let output = Command::new("rustc").arg(argument).output()?;
        Ok(String::from_utf8(output.stdout)?)
    };
    let mut hasher = DefaultHasher::new();
    hasher.write(rustc("-vV")?.as_bytes());
    hash_directory(&changes, &mut hasher)?;
    // Cargo non si accorge se cambia: le librerie già compilate resterebbero quelle di prima.
    let target = root.join("userland").join(format!("{target}.json"));
    hasher.write(&fs::read(target)?);
    let expected = format!("{:016x}", hasher.finish());
    let stamp = output.join("versione");
    if fs::read_to_string(&stamp).is_ok_and(|actual| actual == expected) {
        return Ok(());
    }

    eprintln!("Preparo i sorgenti della libreria standard");
    if output.exists() {
        fs::remove_dir_all(output)?;
    }
    let sysroot = rustc("--print=sysroot")?;
    let original = Path::new(sysroot.trim()).join("lib/rustlib/src/rust/library");
    if !original.is_dir() {
        return Err("mancano i sorgenti di Rust: `rustup component add rust-src`".into());
    }
    copy_folder(&original, source)?;
    apply(&changes.join("nova.patch"), source, output)?;
    copy_folder(&changes.join("files"), source)?;
    fs::write(stamp, expected)?;
    Ok(())
}

/// Applica una modifica ai sorgenti in `source`, che sta dentro `folder`.
pub(crate) fn apply(change: &Path, source: &Path, folder: &Path) -> Result<(), Error> {
    image::execute(
        Command::new("git")
            .current_dir(source)
            // Senza questo limite Git userebbe il repository del progetto e ignorerebbe i file.
            .env("GIT_CEILING_DIRECTORIES", folder)
            .args(["apply", "--whitespace=nowarn"])
            .arg(change),
    )
}

/// Percorsi delle librerie nei messaggi di Cargo, che sono in formato JSON.
fn rlibs(messages: &str) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = messages
        .lines()
        .filter(|line| line.contains(r#""reason":"compiler-artifact""#))
        .flat_map(|line| line.split('"'))
        .filter(|text| text.ends_with(".rlib"))
        .map(PathBuf::from)
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// Riunisce le librerie nella disposizione attesa dal compilatore. Il nome della cartella dipende dal
/// contenuto, così i programmi si ricompilano quando la libreria cambia.
fn assemble(output: &Path, libraries: &[PathBuf], target: &str) -> Result<PathBuf, Error> {
    if libraries.is_empty() {
        return Err("Cargo non ha indicato le librerie compilate".into());
    }
    let mut hasher = DefaultHasher::new();
    for library in libraries {
        hasher.write(&fs::read(library)?);
    }
    let sysroot = output.join(format!("sysroot-{:016x}", hasher.finish()));
    let complete = sysroot.join("completa");
    if complete.is_file() {
        return Ok(sysroot);
    }
    let directory = sysroot.join("lib/rustlib").join(target).join("lib");
    fs::create_dir_all(&directory)?;
    for library in libraries {
        let name = library.file_name().ok_or("libreria senza nome")?;
        fs::copy(library, directory.join(name))?;
    }
    fs::write(complete, "")?;
    Ok(sysroot)
}

fn hash_directory(directory: &Path, hasher: &mut DefaultHasher) -> Result<(), Error> {
    let mut entries = fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        hasher.write(entry.file_name().as_encoded_bytes());
        if entry.file_type()?.is_dir() {
            hash_directory(&entry.path(), hasher)?;
        } else {
            hasher.write(&fs::read(entry.path())?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_programs_are_noticed_before_the_limit() {
        assert!(check_size("prova", MAX_PROGRAM / 2).unwrap().is_none());
        let warning = check_size("prova", MAX_PROGRAM).unwrap().unwrap();
        assert!(warning.contains("100%"), "{warning}");
        assert!(check_size("prova", MAX_PROGRAM + 1).is_err());
    }

    #[test]
    fn libraries_are_found_in_cargo_messages() {
        let messages = r#"{"reason":"compiler-artifact","filenames":["/a/libcore-1.rlib","/a/libcore-1.rmeta"]}
{"reason":"build-script-executed","out_dir":"/a/x.rlib"}
{"reason":"compiler-artifact","filenames":["/a/libcore-1.rlib"]}"#;
        assert_eq!(rlibs(messages), [Path::new("/a/libcore-1.rlib")]);
        assert!(rlibs("").is_empty());
    }
}

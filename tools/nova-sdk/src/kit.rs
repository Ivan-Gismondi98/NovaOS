//! Contenuto della cartella del kit.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use nova_app_manifest::Processor;

use crate::Error;

/// Versione del compilatore con cui è stata preparata la libreria standard: un'altra non la sa leggere.
pub const RUST: &str = "rust.txt";
/// Libreria standard di NOVA OS per ogni processore, da indicare con `--sysroot`.
pub const SYSROOT: &str = "libreria-standard";
/// Descrizione di NOVA OS per il compilatore, e disposizione dei programmi in memoria.
pub const TARGETS: &str = "sistema";
pub const LINKER_SCRIPT: &str = "programma.ld";
/// Sorgenti di `nova-app` e di ciò che usa.
pub const LIBRARY: &str = "librerie";
pub const APPLICATION_LIBRARY: &str = "librerie/graphics/nova-app";
/// Librerie di terze parti, per compilare senza rete.
pub const VENDOR: &str = "terze-parti";
/// Versioni di queste librerie, da cui parte ogni progetto.
pub const LOCK: &str = "Cargo.lock";
pub const TOOL: &str = "nova-sdk";

/// Nome che il compilatore dà a NOVA OS su quel processore.
#[must_use]
pub const fn target(processor: Processor) -> &'static str {
    match processor {
        Processor::X86_64 => "x86_64-unknown-nova",
        Processor::Arm64 => "aarch64-unknown-nova",
    }
}

/// Un kit già preparato.
#[derive(Clone, Debug)]
pub struct Kit(pub PathBuf);

impl Kit {
    /// Il kit che contiene il programma in esecuzione.
    pub fn find() -> Result<Self, Error> {
        let program = env::current_exe()?.canonicalize()?;
        let folder = program
            .parent()
            .ok_or("cartella del programma sconosciuta")?;
        if !folder.join(RUST).is_file() {
            return Err("questo programma va usato dalla cartella del kit".into());
        }
        Ok(Self(folder.into()))
    }

    /// Cargo, con il compilatore del kit.
    fn cargo(&self) -> Result<Command, Error> {
        let version = fs::read_to_string(self.0.join(RUST))?;
        let version = version.trim();
        // Rustup lo sceglie da questa variabile; senza Rustup vale quello installato, che si controlla.
        let output = Command::new("rustc")
            .env("RUSTUP_TOOLCHAIN", version)
            .arg("-V")
            .output()
            .map_err(|error| format!("Rust non si avvia: {error}. Serve la versione {version}"))?;
        let found = String::from_utf8_lossy(&output.stdout).into_owned();
        if found.split(' ').nth(1) != Some(version) {
            return Err(format!(
                "serve Rust {version}: `rustup toolchain install {version}`. Trovato: {}",
                found.trim()
            )
            .into());
        }
        let mut command = Command::new("cargo");
        command
            .env("RUSTUP_TOOLCHAIN", version)
            // Avrebbero la precedenza sulle opzioni indicate qui.
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            // Chi avvia questo programma con `cargo run` lascia le proprie.
            .env_remove("CARGO");
        Ok(command)
    }

    /// Cargo con un comando, per il computer su cui si sviluppa. Senza `is_online` usa solo le librerie del kit.
    pub fn host(&self, arguments: &[&str], is_online: bool) -> Result<Command, Error> {
        let mut command = self.cargo()?;
        command.args(arguments);
        if !is_online {
            command.arg("--offline");
            for setting in [
                r#"source.crates-io.replace-with="nova-sdk""#.into(),
                format!("source.nova-sdk.directory={}", quote(&self.0.join(VENDOR))?),
            ] {
                command.arg("--config").arg(setting);
            }
        }
        Ok(command)
    }

    /// Come [`Self::host`], per NOVA OS. I programmi non contengono i nomi delle cartelle di questo computer.
    pub fn nova(
        &self,
        arguments: &[&str],
        project: &Path,
        processor: Processor,
        is_online: bool,
    ) -> Result<Command, Error> {
        let mut flags = vec![
            format!("--sysroot={}", self.0.join(SYSROOT).display()),
            "-Zunstable-options".into(),
            // I programmi restano sul Rust stabile.
            "-Zallow-features=".into(),
            format!(
                "-Clink-arg=-T{}",
                self.0.join(TARGETS).join(LINKER_SCRIPT).display()
            ),
            "-Cstrip=symbols".into(),
            // I numeri casuali arrivano da `nova-getrandom`, che `nova-app` contiene.
            "--cfg=getrandom_backend=\"custom\"".into(),
            format!("--remap-path-prefix={}=/kit", self.0.display()),
            format!("--remap-path-prefix={}=/progetto", project.display()),
        ];
        let home = env::var_os("CARGO_HOME").map(PathBuf::from);
        if let Some(home) = home.or_else(|| Some(env::home_dir()?.join(".cargo"))) {
            flags.push(format!("--remap-path-prefix={}=/cargo", home.display()));
        }
        let mut command = self.host(arguments, is_online)?;
        command
            .args(["--target", target(processor)])
            // Per la libreria standard modificata e la descrizione del sistema, che Rust non conosce.
            .env("RUSTC_BOOTSTRAP", "1")
            .env("RUST_TARGET_PATH", self.0.join(TARGETS))
            // Con `--target` riguardano solo ciò che finirà su NOVA OS. Questo separatore ammette percorsi con spazi.
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\u{1f}"));
        Ok(command)
    }
}

/// Testo in una configurazione di Cargo.
pub(crate) fn quote(path: &Path) -> Result<String, Error> {
    let text = path.to_str().ok_or("percorso non leggibile")?;
    // Senza interpretare le barre dei percorsi di Windows.
    if text.contains(['\'', '\n']) {
        return Err(format!("percorso non utilizzabile: {text}").into());
    }
    Ok(format!("'{text}'"))
}

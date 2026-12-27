//! Prove con dati alterati: compila `nova-fuzz` in modo che indichi quale codice raggiunge, poi lo avvia.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::Error;
use crate::cargo;
use crate::cli::FuzzOptions;

/// Il solo sistema su cui il compilatore e il programma sono stati provati insieme.
const TARGET: &str = "x86_64-unknown-linux-gnu";

/// Un contatore per ogni tratto di codice, letto da `nova-fuzz`.
const FLAGS: &str = "-Cpasses=sancov-module -Cllvm-args=-sanitizer-coverage-level=3 \
    -Cllvm-args=-sanitizer-coverage-inline-8bit-counters -Ccodegen-units=1";

pub(crate) fn run(options: &FuzzOptions) -> Result<(), Error> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err("le prove con dati alterati richiedono Linux, anche in WSL".into());
    }
    let target_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let build = target_dir.join("fuzz");
    let status = cargo::command()
        .args(["build", "--locked", "--package", "nova-fuzz"])
        .args(["--profile", "fuzz", "--target", TARGET, "--target-dir"])
        .arg(&build)
        .env("RUSTFLAGS", FLAGS)
        // Avrebbe la precedenza.
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .status()
        .map_err(|error| format!("impossibile avviare cargo: {error}"))?;
    if !status.success() {
        return Err(format!("nova-fuzz non si compila ({status})").into());
    }

    let mut command = std::process::Command::new(build.join(TARGET).join("fuzz").join("nova-fuzz"));
    if let Some(file) = &options.repeat {
        command.arg("ripeti").args(&options.targets).arg(file);
    } else {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let seed = options.seed.unwrap_or(now);
        println!("Seme {seed}");
        command
            .arg(target_dir.join("nova/fuzz"))
            .args([options.seconds.to_string(), seed.to_string()])
            .args(&options.targets);
    }
    let status = command
        .status()
        .map_err(|error| format!("impossibile avviare nova-fuzz: {error}"))?;
    if !status.success() {
        return Err("trovati errori, i dati che li causano sono nei file indicati".into());
    }
    Ok(())
}

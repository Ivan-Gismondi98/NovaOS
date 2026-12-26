//! Programmi per Linux da eseguire su NOVA OS.

use std::path::{Path, PathBuf};

use crate::{Error, cargo, image, volume};

const TARGET: &str = "x86_64-unknown-linux-musl";

/// Compila il programma di prova in due forme e vi aggiunge quello che esegue entrambe, già compilato con il
/// kernel. Un file di testo serve a provare il rifiuto. Restituisce nomi e percorsi.
pub(crate) fn programs() -> Result<Vec<(&'static str, PathBuf)>, Error> {
    let target = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .canonicalize()?;
    let runtime = target.join("x86_64-unknown-none/debug/nova-linux-runtime");
    let output = target.join("nova/linux");
    std::fs::create_dir_all(&output)?;
    let smaller = output.join("linux");
    volume::copy_program(&runtime, &smaller)?;
    let mut programs = vec![
        ("linux", smaller),
        (
            "testo",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
        ),
    ];
    // Senza indirizzi fissi il programma si può caricare ovunque: è la forma predefinita di Rust.
    for (name, model) in [("prova-linux", "pic"), ("prova-linux-fissa", "static")] {
        let directory = output.join(model);
        image::execute(
            cargo::command()
                .args(["build", "--release", "--locked", "--quiet"])
                .args(["--package", "nova-linux-test", "--target", TARGET])
                .arg("--target-dir")
                .arg(&directory)
                .env_remove("CARGO_ENCODED_RUSTFLAGS")
                .env(
                    "RUSTFLAGS",
                    format!(
                        "-Ctarget-feature=+crt-static -Crelocation-model={model} -Cstrip=symbols"
                    ),
                ),
        )?;
        programs.push((name, directory.join(TARGET).join("release/nova-linux-test")));
    }
    Ok(programs)
}

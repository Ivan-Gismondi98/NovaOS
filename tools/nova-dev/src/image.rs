//! Immagine FAT avviabile con il programma UEFI.
//!
//! È un volume senza tabella delle partizioni: basta al firmware della VM, non è un disco
//! installabile.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Error, cargo};

const IMAGE_BYTES: u64 = 64 * 1024 * 1024;
const SECTOR_BYTES: u64 = 512;
/// Percorso che il firmware x86-64 cerca su un supporto senza voci di avvio registrate.
const BOOT_FILE: &str = "::/EFI/BOOT/BOOTX64.EFI";

/// Compila il programma UEFI e crea l'immagine in `target/nova/`.
pub(crate) fn create() -> Result<PathBuf, Error> {
    let target_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    eprintln!("> cargo {}", cargo::BUILD_UEFI.join(" "));
    // La cartella è esplicita perché CARGO_TARGET_DIR potrebbe spostare il risultato.
    let mut build = cargo::command();
    build
        .args(cargo::BUILD_UEFI)
        .arg("--target-dir")
        .arg(&target_dir);
    execute(&mut build)?;

    let output_dir = target_dir.join("nova");
    fs::create_dir_all(&output_dir)?;
    let output_dir = output_dir.canonicalize()?;
    let image = output_dir.join("nova-uefi.img");
    write_image(
        &target_dir.join("x86_64-unknown-uefi/debug/nova-uefi-app.efi"),
        &image,
    )?;
    Ok(image)
}

fn write_image(program: &Path, image: &Path) -> Result<(), Error> {
    // Si prepara un file a parte: un errore a metà non lascia un'immagine incompleta.
    let partial = image.with_extension("img.part");
    // File::create svuota un eventuale residuo; set_len lo riempie di zeri.
    File::create(&partial)?.set_len(IMAGE_BYTES)?;

    let sectors = (IMAGE_BYTES / SECTOR_BYTES).to_string();
    mtools(
        "mformat",
        &partial,
        ["-F", "-T", &sectors, "-v", "NOVA", "::"],
    )?;
    mtools("mmd", &partial, ["::/EFI", "::/EFI/BOOT"])?;
    mtools(
        "mcopy",
        &partial,
        [program.as_os_str(), OsStr::new(BOOT_FILE)],
    )?;
    fs::rename(&partial, image)?;
    Ok(())
}

fn mtools<S: AsRef<OsStr>>(
    tool: &str,
    image: &Path,
    args: impl IntoIterator<Item = S>,
) -> Result<(), Error> {
    execute(Command::new(tool).arg("-i").arg(image).args(args))
}

fn execute(command: &mut Command) -> Result<(), Error> {
    let name = command.get_program().display().to_string();
    let status = command
        .status()
        .map_err(|error| format!("impossibile avviare {name}: {error}"))?;
    if !status.success() {
        return Err(format!("{name} non riuscito ({status})").into());
    }
    Ok(())
}

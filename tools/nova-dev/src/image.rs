//! Immagine FAT avviabile, con il kernel o con il programma UEFI di prova.
//!
//! È un volume senza tabella delle partizioni: basta al firmware della VM, non è un disco
//! installabile.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::scenario::{Program, Scenario};
use crate::{Error, cargo, limine};

const IMAGE_BYTES: u64 = 64 * 1024 * 1024;
const SECTOR_BYTES: u64 = 512;
/// Percorso che il firmware x86-64 cerca su un supporto senza voci di avvio registrate.
const BOOT_FILE: &str = "::/EFI/BOOT/BOOTX64.EFI";
/// Limine cerca la configurazione prima di tutto accanto a sé.
const CONFIG_FILE: &str = "::/EFI/BOOT/limine.conf";
const KERNEL_FILE: &str = "::/nova/kernel.elf";

/// Compila ciò che serve allo scenario e ne crea l'immagine in `target/nova/`.
pub(crate) fn create(scenario: &Scenario) -> Result<PathBuf, Error> {
    let target_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let output_dir = target_dir.join("nova");
    fs::create_dir_all(&output_dir)?;
    let output_dir = output_dir.canonicalize()?;
    let image = output_dir.join(format!("nova-{}.img", scenario.name));

    match scenario.program {
        Program::Uefi => {
            build(cargo::BUILD_UEFI, &target_dir)?;
            let program = target_dir.join("x86_64-unknown-uefi/debug/nova-uefi-app.efi");
            write_image(&image, &[(&program, BOOT_FILE)])?;
        }
        Program::Kernel { command_line } => {
            build(cargo::BUILD_KERNEL, &target_dir)?;
            let kernel = target_dir.join("x86_64-unknown-none/debug/nova-kernel");
            let loader = limine::program(&output_dir)?;
            let config = image.with_extension("conf");
            fs::write(&config, loader_config(command_line))?;
            write_image(
                &image,
                &[
                    (&loader, BOOT_FILE),
                    (&config, CONFIG_FILE),
                    (&kernel, KERNEL_FILE),
                ],
            )?;
        }
    }
    Ok(image)
}

fn build(args: &[&str], target_dir: &Path) -> Result<(), Error> {
    eprintln!("> cargo {}", args.join(" "));
    // La cartella è esplicita perché CARGO_TARGET_DIR potrebbe spostare il risultato.
    execute(
        cargo::command()
            .args(args)
            .arg("--target-dir")
            .arg(target_dir),
    )
}

fn loader_config(command_line: &str) -> String {
    // Avvio immediato, senza menu. `kaslr` sposta il kernel a ogni avvio.
    format!(
        "timeout: 0\n\
         editor_enabled: no\n\
         \n\
         /NOVA OS\n\
         protocol: limine\n\
         path: boot():/nova/kernel.elf\n\
         kaslr: yes\n\
         cmdline: {command_line}\n"
    )
}

/// Crea il volume e vi copia i file, indicati con percorso di origine e di destinazione.
fn write_image(image: &Path, files: &[(&Path, &str)]) -> Result<(), Error> {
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
    mtools("mmd", &partial, ["::/EFI", "::/EFI/BOOT", "::/nova"])?;
    for (source, destination) in files {
        mtools(
            "mcopy",
            &partial,
            [source.as_os_str(), OsStr::new(destination)],
        )?;
    }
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

pub(crate) fn execute(command: &mut Command) -> Result<(), Error> {
    let name = command.get_program().display().to_string();
    let status = command
        .status()
        .map_err(|error| format!("impossibile avviare {name}: {error}"))?;
    if !status.success() {
        return Err(format!("{name} non riuscito ({status})").into());
    }
    Ok(())
}

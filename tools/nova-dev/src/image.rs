//! Immagine FAT avviabile, con il kernel o con il programma UEFI di prova.
//!
//! È un volume senza tabella delle partizioni: basta al firmware della VM, non è un disco
//! installabile.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::scenario::{Devices, Program, Scenario};
use crate::{Error, cargo, limine, volume};

const IMAGE_BYTES: u64 = 128 * 1024 * 1024;
const SECTOR_BYTES: u64 = 512;
/// Percorso che il firmware x86-64 cerca su un supporto senza voci di avvio registrate.
const BOOT_FILE: &str = "::/EFI/BOOT/BOOTX64.EFI";
/// Limine cerca la configurazione prima di tutto accanto a sé.
const CONFIG_FILE: &str = "::/EFI/BOOT/limine.conf";
const KERNEL_FILE: &str = "::/nova/kernel.elf";

const MODULE_FILE: &str = "::/nova/prova.txt";
/// Lo confronta kernel/nova-kernel nella prova `dati`.
const MODULE: &str = "modulo di prova di NOVA OS\n";

const PROGRAM_FILE: &str = "::/nova/programma.elf";
const MANAGER_FILE: &str = "::/nova/servizi.elf";
const MANAGER_MODULE: &str = "module_path: boot():/nova/servizi.elf\nmodule_string: servizi\n";
/// Moduli aggiunti agli scenari con dispositivi: nome del programma, percorso e nome del modulo.
const DEVICE_PROGRAMS: [(&str, &str, &str); 12] = [
    (
        "nova-device-manager",
        "::/nova/dispositivi.elf",
        "dispositivi",
    ),
    (
        "nova-random-driver",
        "::/nova/driver-casuale.elf",
        "driver-casuale",
    ),
    (
        "nova-disk-driver",
        "::/nova/driver-disco.elf",
        "driver-disco",
    ),
    (
        "nova-ethernet-driver",
        "::/nova/driver-rete.elf",
        "driver-rete",
    ),
    (
        "nova-input-driver",
        "::/nova/driver-input.elf",
        "driver-input",
    ),
    (
        "nova-screen-driver",
        "::/nova/driver-schermo.elf",
        "driver-schermo",
    ),
    (
        "nova-boot-screen-driver",
        "::/nova/driver-schermo-avvio.elf",
        "driver-schermo-avvio",
    ),
    (
        "nova-sound-driver",
        "::/nova/driver-audio.elf",
        "driver-audio",
    ),
    ("nova-audio-service", "::/nova/audio.elf", "audio"),
    ("nova-network-service", "::/nova/rete.elf", "rete"),
    ("nova-storage", "::/nova/file.elf", "file"),
    ("nova-volume-manager", "::/nova/volumi.elf", "volumi"),
];

/// Programma iniziale, aggiunto solo dove serve il sistema completo.
const SYSTEM_FILE: &str = "::/nova/sistema.elf";

/// Crea l'immagine di un solo scenario.
pub(crate) fn create(scenario: &Scenario) -> Result<PathBuf, Error> {
    Builder::prepare(&[scenario.program])?.create(scenario)
}

/// Programmi già compilati, da cui si possono creare più immagini in parallelo.
pub(crate) struct Builder {
    target_dir: PathBuf,
    output_dir: PathBuf,
}

impl Builder {
    /// Compila i programmi e, se serve il kernel, scarica il loader.
    pub(crate) fn prepare(programs: &[Program]) -> Result<Self, Error> {
        let target_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let output_dir = target_dir.join("nova");
        fs::create_dir_all(&output_dir)?;
        let builder = Self {
            target_dir: target_dir.canonicalize()?,
            output_dir: output_dir.canonicalize()?,
        };
        for program in programs {
            match program {
                Program::Kernel => {
                    builder.build(cargo::BUILD_KERNEL)?;
                    limine::program(&builder.output_dir)?;
                }
                Program::Uefi => builder.build(cargo::BUILD_UEFI)?,
            }
        }
        Ok(builder)
    }

    fn build(&self, args: &[&str]) -> Result<(), Error> {
        eprintln!("> cargo {}", args.join(" "));
        // La cartella è esplicita perché CARGO_TARGET_DIR potrebbe spostare il risultato.
        execute(
            cargo::command()
                .args(args)
                .arg("--target-dir")
                .arg(&self.target_dir),
        )
    }

    /// Crea l'immagine in `target/nova/`.
    pub(crate) fn create(&self, scenario: &Scenario) -> Result<PathBuf, Error> {
        let image = self.output_dir.join(format!("nova-{}.img", scenario.name));
        match scenario.program {
            Program::Uefi => {
                let program = self
                    .target_dir
                    .join("x86_64-unknown-uefi/debug/nova-uefi-app.efi");
                write_image(&image, &[(&program, BOOT_FILE)])?;
            }
            Program::Kernel => {
                let programs = self.target_dir.join("x86_64-unknown-none/debug");
                let kernel = programs.join("nova-kernel");
                let program = programs.join("nova-test-program");
                let manager = programs.join("nova-service-manager");
                let system = programs.join("nova-system");
                let loader = limine::program(&self.output_dir)?;
                let config = image.with_extension("conf");
                fs::write(&config, loader_config(scenario))?;
                let module = image.with_extension("txt");
                let mut files = vec![
                    (loader.as_path(), BOOT_FILE),
                    (config.as_path(), CONFIG_FILE),
                    (kernel.as_path(), KERNEL_FILE),
                ];
                if scenario.optional_data {
                    fs::write(&module, MODULE)?;
                    files.push((&module, MODULE_FILE));
                }
                if scenario.programs {
                    files.push((&program, PROGRAM_FILE));
                }
                if uses_manager(scenario) {
                    files.push((&manager, MANAGER_FILE));
                }
                let device_programs =
                    DEVICE_PROGRAMS.map(|(name, path, _)| (programs.join(name), path));
                if scenario.devices != Devices::None {
                    let files_to_add = device_programs.iter();
                    files.extend(files_to_add.map(|(source, path)| (source.as_path(), *path)));
                }
                if scenario.devices.has_system() {
                    files.push((&system, SYSTEM_FILE));
                }
                write_image(&image, &files)?;
            }
        }
        Ok(image)
    }
}

/// Il gestore dei servizi serve alle prove e al sistema completo.
fn uses_manager(scenario: &Scenario) -> bool {
    scenario.programs || scenario.devices.has_system()
}

fn loader_config(scenario: &Scenario) -> String {
    // Avvio immediato, senza menu. `kaslr` sposta il kernel a ogni avvio.
    let mut config = format!(
        "timeout: 0\n\
         editor_enabled: no\n\
         \n\
         /NOVA OS\n\
         protocol: limine\n\
         path: boot():/nova/kernel.elf\n\
         kaslr: yes\n\
         cmdline: prova={}",
        scenario.name
    );
    if scenario.devices.has_system() {
        config.push_str(&format!(
            " volume={}\n\
             module_path: boot():/nova/sistema.elf\n\
             module_string: sistema",
            volume::SYSTEM
        ));
    }
    config.push('\n');
    if scenario.optional_data {
        config.push_str(
            "resolution: 1280x800\n\
             module_path: boot():/nova/prova.txt\n\
             module_string: prova\n",
        );
    }
    if scenario.programs {
        config.push_str(
            "module_path: boot():/nova/programma.elf\n\
             module_string: programma\n",
        );
    }
    if uses_manager(scenario) {
        config.push_str(MANAGER_MODULE);
    }
    if scenario.devices != Devices::None {
        for (_, path, name) in DEVICE_PROGRAMS {
            let path = path.trim_start_matches("::");
            config.push_str(&format!(
                "module_path: boot():{path}\nmodule_string: {name}\n"
            ));
        }
    }
    config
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

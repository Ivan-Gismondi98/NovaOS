//! Immagine FAT avviabile, con il kernel o con il programma UEFI di prova.
//!
//! È un volume senza tabella delle partizioni: basta al firmware della VM, non è un disco
//! installabile.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::scenario::{self, Devices, Program, Scenario};
use crate::{Error, cargo, limine, volume};

const IMAGE_BYTES: u64 = 128 * 1024 * 1024;
/// Volume di avvio di una versione installata.
const INSTALLED_BYTES: u64 = 64 * 1024 * 1024;
/// Volume con il solo programma che sceglie la versione.
const SELECTOR_BYTES: u64 = 16 * 1024 * 1024;
const SECTOR_BYTES: u64 = 512;
/// Percorso che il firmware x86-64 cerca su un supporto senza voci di avvio registrate.
const BOOT_FILE: &str = "::/EFI/BOOT/BOOTX64.EFI";
/// Loader di una delle due versioni installate. Lo stesso percorso è in boot/nova-boot-selector.
const SLOT_BOOT_FILE: &str = "::/nova/avvio.efi";
const SLOT_CONFIG_FILE: &str = "::/nova/limine.conf";
/// Limine cerca la configurazione prima di tutto accanto a sé.
const CONFIG_FILE: &str = "::/EFI/BOOT/limine.conf";
const KERNEL_FILE: &str = "::/nova/kernel.elf";

const MODULE_FILE: &str = "::/nova/prova.txt";
/// Lo confronta kernel/nova-kernel nella prova `dati`.
const MODULE: &str = "modulo di prova di NOVA OS\n";

/// Programmi del supporto di installazione: nome, percorso e nome del modulo.
const MEDIUM_PROGRAMS: [(&str, &str, &str); 6] = [
    ("nova-rescue", "::/nova/recupero.elf", "sistema"),
    (
        "nova-rescue-test",
        "::/nova/assistente.elf",
        nova_supervision::rescue::MODULE,
    ),
    (
        "nova-device-manager",
        "::/nova/dispositivi.elf",
        "dispositivi",
    ),
    (
        "nova-disk-driver",
        "::/nova/driver-disco.elf",
        "driver-disco",
    ),
    ("nova-sata-driver", "::/nova/driver-sata.elf", "driver-sata"),
    ("nova-usb-driver", "::/nova/driver-usb.elf", "driver-usb"),
];

const PROGRAM_FILE: &str = "::/nova/programma.elf";
const MANAGER_FILE: &str = "::/nova/servizi.elf";
const MANAGER_MODULE: &str = "module_path: boot():/nova/servizi.elf\nmodule_string: servizi\n";
/// Moduli aggiunti agli scenari con dispositivi: nome del programma, percorso e nome del modulo.
const DEVICE_PROGRAMS: [(&str, &str, &str); 14] = [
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
    ("nova-sata-driver", "::/nova/driver-sata.elf", "driver-sata"),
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
    ("nova-usb-driver", "::/nova/driver-usb.elf", "driver-usb"),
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

/// Driver sostituiti da altri che si guastano a comando, vedere [`Devices::has_faults`].
const FAULTY_PROGRAMS: [(&str, &str); 2] = [
    ("nova-input-driver", "nova-faulty-input-driver"),
    ("nova-screen-driver", "nova-faulty-screen-driver"),
];

/// Programma iniziale, aggiunto solo dove serve il sistema completo.
const SYSTEM_FILE: &str = "::/nova/sistema.elf";

/// Crea l'immagine di un solo scenario.
pub(crate) fn create(scenario: &Scenario) -> Result<PathBuf, Error> {
    Builder::prepare(&[scenario.program])?.create(scenario)
}

/// Come [`create`], ma con il kernel sempre nella stessa posizione, dove GDB lo cerca.
pub(crate) fn create_for_debugger(scenario: &Scenario) -> Result<PathBuf, Error> {
    let mut builder = Builder::prepare(&[scenario.program])?;
    builder.is_for_debugger = true;
    builder.create(scenario)
}

/// Kernel, con i dati per GDB, nella cartella dei risultati.
pub(crate) const KERNEL_PATH: &str = "x86_64-unknown-none/debug/nova-kernel";

/// Programmi già compilati, da cui si possono creare più immagini in parallelo.
pub(crate) struct Builder {
    target_dir: PathBuf,
    output_dir: PathBuf,
    is_for_debugger: bool,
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
            is_for_debugger: false,
        };
        for program in programs {
            match program {
                Program::Kernel => {
                    builder.build(cargo::BUILD_KERNEL)?;
                    builder.build(cargo::BUILD_UEFI)?;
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
            cargo::build_command()?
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
                write_image(&image, IMAGE_BYTES, &[(&program, BOOT_FILE)])?;
            }
            Program::Kernel => {
                let programs = self.target_dir.join("x86_64-unknown-none/debug");
                let kernel = programs.join("nova-kernel");
                let program = programs.join("nova-test-program");
                let manager = programs.join("nova-service-manager");
                let system = programs.join("nova-system");
                let loader = limine::program(&self.output_dir)?;
                let config = image.with_extension("conf");
                let mut content = loader_config(scenario);
                if self.is_for_debugger {
                    content = content.replace("kaslr: yes", "kaslr: no");
                }
                fs::write(&config, content)?;
                let module = image.with_extension("txt");
                let is_installed = scenario.devices.has_slots();
                let (boot_file, config_file) = if is_installed {
                    let selector = self
                        .target_dir
                        .join("x86_64-unknown-uefi/debug/nova-boot-selector.efi");
                    let files = [(selector.as_path(), BOOT_FILE)];
                    write_image(&selector_path(&image), SELECTOR_BYTES, &files)?;
                    (SLOT_BOOT_FILE, SLOT_CONFIG_FILE)
                } else {
                    (BOOT_FILE, CONFIG_FILE)
                };
                let mut files = vec![
                    (loader.as_path(), boot_file),
                    (config.as_path(), config_file),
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
                let device_programs = DEVICE_PROGRAMS.map(|(name, path, _)| {
                    let faulty = FAULTY_PROGRAMS.iter().find(|(good, _)| *good == name);
                    let faulty = faulty.filter(|_| scenario.devices.has_faults());
                    (
                        programs.join(faulty.map_or(name, |(_, faulty)| faulty)),
                        path,
                    )
                });
                if scenario.devices != Devices::None {
                    let files_to_add = device_programs.iter();
                    files.extend(files_to_add.map(|(source, path)| (source.as_path(), *path)));
                }
                if scenario.devices.has_system() {
                    files.push((&system, SYSTEM_FILE));
                }
                if scenario.devices.has_medium() {
                    let config = image.with_extension("supporto.conf");
                    let mut content = loader_start(scenario.name);
                    content.push('\n');
                    add_modules(&mut content, &MEDIUM_PROGRAMS);
                    fs::write(&config, content)?;
                    let programs =
                        MEDIUM_PROGRAMS.map(|(name, path, _)| (programs.join(name), path));
                    let mut files = vec![
                        (loader.as_path(), BOOT_FILE),
                        (config.as_path(), CONFIG_FILE),
                        (kernel.as_path(), KERNEL_FILE),
                    ];
                    let programs = programs.iter();
                    files.extend(programs.map(|(source, path)| (source.as_path(), *path)));
                    write_smaller(&medium_path(&image), INSTALLED_BYTES, &files)?;
                }
                let size = if is_installed {
                    INSTALLED_BYTES
                } else {
                    IMAGE_BYTES
                };
                write_smaller(&image, size, &files)?;
            }
        }
        Ok(image)
    }
}

/// Volume che il firmware avvia prima di `image`.
pub(crate) fn selector_path(image: &Path) -> PathBuf {
    image.with_extension("scelta.img")
}

/// Volume di avvio del supporto di installazione.
pub(crate) fn medium_path(image: &Path) -> PathBuf {
    image.with_extension("supporto.img")
}

/// Il gestore dei servizi serve alle prove e al sistema completo.
fn uses_manager(scenario: &Scenario) -> bool {
    scenario.programs || scenario.devices.has_system()
}

fn loader_config(scenario: &Scenario) -> String {
    let mut config = loader_start(scenario.name);
    if scenario.devices.has_system() {
        // Con due versioni il volume dipende da quella scelta all'avvio.
        if !scenario.devices.has_slots() {
            config.push_str(&format!(" volume={}", volume::SYSTEM));
        }
        config.push_str(
            "\n\
             module_path: boot():/nova/sistema.elf\n\
             module_string: sistema",
        );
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
        add_modules(&mut config, &DEVICE_PROGRAMS);
    }
    config
}

/// Configurazione fino agli argomenti del kernel, che si possono completare sulla stessa riga.
fn loader_start(scenario: &str) -> String {
    // Senza una prova il sistema resta a disposizione di chi lo usa.
    let is_real = [scenario::REAL.name, scenario::PORTABLE.name].contains(&scenario);
    let test = if is_real {
        String::new()
    } else {
        format!(" prova={scenario}")
    };
    // Avvio immediato, senza menu. `kaslr` sposta il kernel a ogni avvio.
    format!(
        "timeout: 0\n\
         editor_enabled: no\n\
         \n\
         /NOVA OS\n\
         protocol: limine\n\
         path: boot():/nova/kernel.elf\n\
         kaslr: yes\n\
         cmdline:{test}"
    )
}

fn add_modules(config: &mut String, programs: &[(&str, &str, &str)]) {
    for (_, path, name) in programs {
        let path = path.trim_start_matches("::");
        config.push_str(&format!(
            "module_path: boot():{path}\nmodule_string: {name}\n"
        ));
    }
}

/// Come [`write_image`], senza i dati per il debugger: un aggiornamento trasporta tutto il contenuto, e il kernel
/// conserva una copia di ogni programma in uno heap che non supera 64 MiB.
fn write_smaller(image: &Path, size: u64, files: &[(&Path, &str)]) -> Result<(), Error> {
    let folder = image.with_extension("programmi");
    fs::create_dir_all(&folder)?;
    let mut smaller = Vec::new();
    for (source, destination) in files {
        if !destination.ends_with(".elf") {
            smaller.push((source.to_path_buf(), *destination));
            continue;
        }
        let program = folder.join(source.file_name().ok_or("programma senza nome")?);
        volume::copy_program(source, &program)?;
        smaller.push((program, *destination));
    }
    let files: Vec<_> = smaller
        .iter()
        .map(|(source, destination)| (source.as_path(), *destination))
        .collect();
    write_image(image, size, &files)
}

/// Crea il volume e vi copia i file, indicati con percorso di origine e di destinazione.
fn write_image(image: &Path, size: u64, files: &[(&Path, &str)]) -> Result<(), Error> {
    // Si prepara un file a parte: un errore a metà non lascia un'immagine incompleta.
    let partial = image.with_extension("img.part");
    // File::create svuota un eventuale residuo; set_len lo riempie di zeri.
    File::create(&partial)?.set_len(size)?;

    let sectors = (size / SECTOR_BYTES).to_string();
    // FAT32 richiede più spazio di quello del volume più piccolo.
    let format = if size < INSTALLED_BYTES {
        [].as_slice()
    } else {
        &["-F"]
    };
    // Il numero di serie sarebbe casuale.
    let options = ["-T", &sectors, "-v", "NOVA", "-N", "4e4f5641", "::"];
    mtools("mformat", &partial, format.iter().chain(&options))?;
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

pub(crate) fn mtools<S: AsRef<OsStr>>(
    tool: &str,
    image: &Path,
    args: impl IntoIterator<Item = S>,
) -> Result<(), Error> {
    execute(
        Command::new(tool)
            // Le date nei volumi non dipendono dal momento in cui si creano: 1° gennaio 2026.
            .env("SOURCE_DATE_EPOCH", "1767225600")
            .arg("-i")
            .arg(image)
            .args(args),
    )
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

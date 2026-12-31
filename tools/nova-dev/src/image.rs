//! Immagine FAT avviabile, con il kernel o con il programma UEFI di prova.
//!
//! È un volume senza tabella delle partizioni: basta al firmware della VM, non è un disco
//! installabile.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::architecture::Architecture;
use crate::scenario::{self, Devices, Program, Scenario};
use crate::{Error, arm64, cargo, firmware, limine, progress, std_library, volume};

const IMAGE_BYTES: u64 = 128 * 1024 * 1024;
/// Volume di avvio di una versione installata.
const INSTALLED_BYTES: u64 = 64 * 1024 * 1024;
/// Volume con il solo programma che sceglie la versione.
const SELECTOR_BYTES: u64 = 16 * 1024 * 1024;
const SECTOR_BYTES: u64 = 512;
/// Percorso che il firmware x86-64 cerca su un supporto senza voci di avvio registrate.
const BOOT_FILE: &str = "::/EFI/BOOT/BOOTX64.EFI";
/// Come sopra, per ARM64.
const ARM64_BOOT_FILE: &str = "::/EFI/BOOT/BOOTAA64.EFI";
/// Caricatore di una delle due versioni installate. Lo stesso percorso è in boot/nova-boot-selector.
const SLOT_BOOT_FILE: &str = "::/nova/avvio.efi";
/// Configurazione del caricatore. Lo stesso percorso è in boot/nova-boot-loader.
const CONFIG_FILE: &str = "::/nova/avvio.conf";
const SLOT_LIMINE_FILE: &str = "::/nova/limine.conf";
/// Limine cerca la configurazione prima di tutto accanto a sé.
const LIMINE_FILE: &str = "::/EFI/BOOT/limine.conf";
/// Come sopra, per i computer senza firmware UEFI: Limine cerca questi nomi.
const OLD_BOOT_FILE: &str = "::/limine-bios.sys";
const OLD_LIMINE_FILE: &str = "::/limine.conf";
const KERNEL_FILE: &str = "::/nova/kernel.elf";

/// Licenza del programma delle schede Wi-Fi, contenuto nel loro driver.
const WIFI_LICENSE_FILE: &str = "::/nova/licenza-realtek.txt";

const MODULE_FILE: &str = "::/nova/prova.txt";
/// Lo confronta kernel/nova-kernel nella prova `dati`.
const MODULE: &str = "modulo di prova di NOVA OS\n";

/// Programmi del supporto di installazione: nome, percorso e nome del modulo.
const MEDIUM_PROGRAMS: [(&str, &str, &str); 5] = [
    ("nova-rescue", "::/nova/recupero.elf", "sistema"),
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

/// Assistente senza schermo, che non fa domande.
const TEST_ASSISTANT: &str = "nova-rescue-test";
/// Assistente vero, disegnato allo stesso modo su ogni processore.
const WINDOW_ASSISTANT: &str = "prova-installazione";
const ASSISTANT_FILE: &str = "::/nova/assistente.elf";
/// Programmi che il supporto contiene in più se l'assistente ha una finestra. Schermo e input si guastano a comando.
const WINDOW_PROGRAMS: [(&str, &str, &str); 5] = [
    (
        "nova-faulty-input-driver",
        "::/nova/driver-input.elf",
        "driver-input",
    ),
    (
        "nova-faulty-screen-driver",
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
    (
        "nova-audio-service",
        "::/nova/audio.elf",
        nova_supervision::rescue::AUDIO,
    ),
];
const GRAPHICS_FILE: &str = "::/nova/grafica.elf";
const READER_FILE: &str = "::/nova/lettore.elf";

const PROGRAM_FILE: &str = "::/nova/programma.elf";
const PROGRAM_MODULE: &str = "modulo = programma /nova/programma.elf\n";
const MANAGER_FILE: &str = "::/nova/servizi.elf";
const MANAGER_MODULE: &str = "modulo = servizi /nova/servizi.elf\n";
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

/// Programma che porta in memoria il kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Loader {
    /// Quello del sistema (decisione 0003).
    Limine,
    /// `boot/nova-boot-loader`, ancora in prova (decisione 0182).
    Nova,
}

/// Crea l'immagine di un solo scenario.
pub(crate) fn create(scenario: &Scenario) -> Result<PathBuf, Error> {
    create_with(scenario, Loader::Limine)
}

/// Come [`create`], con il caricatore indicato.
pub(crate) fn create_with(scenario: &Scenario, loader: Loader) -> Result<PathBuf, Error> {
    Builder::prepare_one(scenario, loader)?.create(scenario)
}

/// Come [`create`], ma con il kernel sempre nella stessa posizione, dove GDB lo cerca.
pub(crate) fn create_for_debugger(scenario: &Scenario) -> Result<PathBuf, Error> {
    let mut builder = Builder::prepare_one(scenario, Loader::Limine)?;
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
    loader: Loader,
    /// Programma delle schede Wi-Fi, solo per i computer veri.
    wifi_firmware: Option<PathBuf>,
}

impl Builder {
    /// Compila i programmi per le prove e, se serve, scarica Limine.
    pub(crate) fn prepare(programs: &[Program], loader: Loader) -> Result<Self, Error> {
        Self::prepare_with(programs, loader, false)
    }

    /// Come [`Self::prepare`], per una sola immagine, che può essere destinata a un computer vero.
    fn prepare_one(scenario: &Scenario, loader: Loader) -> Result<Self, Error> {
        Self::prepare_with(&[scenario.program], loader, is_real(scenario))
    }

    fn prepare_with(programs: &[Program], loader: Loader, is_real: bool) -> Result<Self, Error> {
        let target_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let output_dir = target_dir.join("nova");
        fs::create_dir_all(&output_dir)?;
        let output_dir = output_dir.canonicalize()?;
        let wifi_firmware = is_real.then(|| firmware::wifi(&output_dir)).transpose()?;
        let builder = Self {
            target_dir: target_dir.canonicalize()?,
            output_dir,
            is_for_debugger: false,
            loader,
            wifi_firmware,
        };
        for program in programs {
            match program {
                Program::Kernel => {
                    builder.build(cargo::BUILD_KERNEL)?;
                    builder.build(cargo::BUILD_UEFI)?;
                    builder.loader_program(loader)?;
                }
                Program::Uefi => builder.build(cargo::BUILD_UEFI)?,
                Program::Arm64Kernel => {
                    builder.build(cargo::BUILD_ARM64)?;
                    limine::arm64_program(&builder.output_dir)?;
                }
            }
        }
        Ok(builder)
    }

    fn build(&self, args: &[&str]) -> Result<(), Error> {
        eprintln!("> cargo {}", args.join(" "));
        // La cartella è esplicita perché CARGO_TARGET_DIR potrebbe spostare il risultato.
        let mut command = cargo::build_command()?;
        command
            .args(args)
            .arg("--target-dir")
            .arg(&self.target_dir)
            .env_remove(firmware::WIFI_VARIABLE);
        if let Some(file) = &self.wifi_firmware {
            command.env(firmware::WIFI_VARIABLE, file);
        }
        execute(&mut command)
    }

    /// Alcuni scenari provano proprio il caricatore di NOVA OS.
    fn loader(&self, scenario: &Scenario) -> Loader {
        if scenario.devices.needs_nova_loader() {
            Loader::Nova
        } else if scenario.devices.is_old() {
            Loader::Limine
        } else {
            self.loader
        }
    }

    fn loader_program(&self, loader: Loader) -> Result<PathBuf, Error> {
        match loader {
            Loader::Nova => Ok(self
                .target_dir
                .join("x86_64-unknown-uefi/debug/nova-boot-loader.efi")),
            Loader::Limine => limine::program(&self.output_dir),
        }
    }

    /// Scrive in `file` la configurazione, nel formato del caricatore, e ne restituisce il percorso nel volume.
    fn write_config(
        &self,
        scenario: &Scenario,
        file: &Path,
        content: &str,
        limine_file: &'static str,
    ) -> Result<&'static str, Error> {
        match self.loader(scenario) {
            Loader::Nova => fs::write(file, content)?,
            Loader::Limine => {
                // Una chiavetta si prova su computer diversi, spesso senza porta seriale.
                let tests = is_portable(scenario).then(computer_tests);
                fs::write(file, limine::config(content, tests.as_deref()))?;
                return Ok(limine_file);
            }
        }
        Ok(CONFIG_FILE)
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
            Program::Arm64Kernel => {
                let programs = self
                    .target_dir
                    .join(Architecture::Arm64.system_target())
                    .join("debug");
                let kernel = programs.join("nova-kernel");
                let program = programs.join("nova-test-program");
                let manager = programs.join("nova-service-manager");
                let loader = limine::arm64_program(&self.output_dir)?;
                let config = image.with_extension("conf");
                fs::write(&config, limine::config(&loader_config(scenario), None))?;
                let module = image.with_extension("txt");
                let mut files = vec![
                    (loader.as_path(), ARM64_BOOT_FILE),
                    (config.as_path(), LIMINE_FILE),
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
                let device_programs = device_files(scenario, &programs);
                let system = programs.join("nova-system");
                let mut size = INSTALLED_BYTES;
                if scenario.devices != Devices::None {
                    let files_to_add = device_programs.iter();
                    files.extend(files_to_add.map(|(source, path)| (source.as_path(), *path)));
                    size = IMAGE_BYTES;
                }
                if scenario.devices.has_system() {
                    files.push((&system, SYSTEM_FILE));
                }
                write_smaller(&image, size, &files)?;
            }
            Program::Kernel => {
                let programs = self.target_dir.join("x86_64-unknown-none/debug");
                let kernel = programs.join("nova-kernel");
                let program = programs.join("nova-test-program");
                let manager = programs.join("nova-service-manager");
                let system = programs.join("nova-system");
                let loader = self.loader_program(self.loader(scenario))?;
                let config = image.with_extension("conf");
                let mut content = loader_config(scenario);
                if self.is_for_debugger {
                    content.push_str("posizione = fissa\n");
                }
                let module = image.with_extension("txt");
                let is_installed = scenario.devices.has_slots();
                let (boot_file, limine_file) = if is_installed {
                    let selector = self
                        .target_dir
                        .join("x86_64-unknown-uefi/debug/nova-boot-selector.efi");
                    let files = [(selector.as_path(), BOOT_FILE)];
                    write_image(&selector_path(&image), SELECTOR_BYTES, &files)?;
                    (SLOT_BOOT_FILE, SLOT_LIMINE_FILE)
                } else {
                    (BOOT_FILE, LIMINE_FILE)
                };
                let config_file = self.write_config(scenario, &config, &content, limine_file)?;
                let mut files = vec![
                    (loader.as_path(), boot_file),
                    (config.as_path(), config_file),
                    (kernel.as_path(), KERNEL_FILE),
                ];
                // Una versione installata deve poter partire anche senza firmware UEFI.
                let has_limine = self.loader(scenario) == Loader::Limine;
                let old_loader = (is_installed && has_limine)
                    .then(|| limine::old_program(&self.output_dir))
                    .transpose()?;
                if let Some(old_loader) = &old_loader {
                    files.push((old_loader, OLD_BOOT_FILE));
                    files.push((&config, OLD_LIMINE_FILE));
                }
                let license = progress::root().join(firmware::WIFI_LICENSE);
                if self.wifi_firmware.is_some() {
                    files.push((&license, WIFI_LICENSE_FILE));
                }
                if scenario.optional_data {
                    fs::write(&module, MODULE)?;
                    files.push((&module, MODULE_FILE));
                }
                if scenario.programs || is_portable(scenario) {
                    files.push((&program, PROGRAM_FILE));
                }
                if uses_manager(scenario) {
                    files.push((&manager, MANAGER_FILE));
                }
                let device_programs = device_files(scenario, &programs);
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
                    let medium = medium_programs(scenario, &programs)?;
                    for (_, path, name) in &medium {
                        add_module(&mut content, path, name);
                    }
                    let config_file =
                        self.write_config(scenario, &config, &content, LIMINE_FILE)?;
                    let mut files = vec![
                        (loader.as_path(), BOOT_FILE),
                        (config.as_path(), config_file),
                        (kernel.as_path(), KERNEL_FILE),
                    ];
                    if let Some(old_loader) = &old_loader {
                        files.push((old_loader, OLD_BOOT_FILE));
                        files.push((&config, OLD_LIMINE_FILE));
                    }
                    let medium = medium.iter();
                    files.extend(medium.map(|(source, path, _)| (source.as_path(), *path)));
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

/// Il driver dei numeri casuali serve solo a una prova. Altrove, dato che i moduli non possono essere di più, lascia il
/// posto a quello della radio simulata, a quello degli appunti in comune con l'altro computer o, sui computer veri, a
/// quello delle schede Wi-Fi.
fn device_programs(scenario: &Scenario) -> [(&'static str, &'static str, &'static str); 14] {
    DEVICE_PROGRAMS.map(|program| match program.0 {
        "nova-random-driver" if scenario.devices.has_radio() => (
            "nova-simulated-radio",
            "::/nova/driver-radio-simulata.elf",
            "driver-radio-simulata",
        ),
        "nova-random-driver" if scenario.devices.has_host_text() => (
            "nova-host-text-driver",
            "::/nova/driver-appunti.elf",
            "driver-appunti",
        ),
        "nova-random-driver" if is_real(scenario) => (
            "nova-wireless-driver",
            "::/nova/driver-wifi.elf",
            "driver-wifi",
        ),
        _ => program,
    })
}

/// File dei programmi di [`device_programs`], nella cartella `programs`, e percorsi nell'immagine.
fn device_files(scenario: &Scenario, programs: &Path) -> [(PathBuf, &'static str); 14] {
    device_programs(scenario).map(|(name, path, _)| {
        let faulty = FAULTY_PROGRAMS.iter().find(|(good, _)| *good == name);
        let faulty = faulty.filter(|_| scenario.devices.has_faults());
        let name = faulty.map_or(name, |(_, faulty)| faulty);
        (programs.join(name), path)
    })
}

fn loader_config(scenario: &Scenario) -> String {
    let mut config = loader_start(scenario.name);
    if scenario.devices == Devices::KernelScreen {
        config.push_str(" messaggi=schermo");
    }
    if scenario.devices.has_system() {
        // Con due versioni il volume dipende da quella scelta all'avvio.
        if scenario.devices.has_slots() {
            config.push_str(&format!(" {UNSEALED}"));
        } else {
            config.push_str(&format!(" volume={}", volume::SYSTEM));
        }
        config.push_str("\nmodulo = sistema /nova/sistema.elf");
    }
    config.push('\n');
    if scenario.optional_data {
        config.push_str("schermo = 1280x800\nmodulo = prova /nova/prova.txt\n");
    }
    if scenario.programs {
        config.push_str(PROGRAM_MODULE);
    }
    if uses_manager(scenario) {
        config.push_str(MANAGER_MODULE);
    }
    if scenario.devices != Devices::None {
        add_modules(&mut config, &device_programs(scenario));
    }
    config
}

/// Configurazione fino agli argomenti del kernel, che si possono completare sulla stessa riga.
fn loader_start(scenario: &str) -> String {
    // Senza una prova il sistema resta a disposizione di chi lo usa.
    let test = if REAL.contains(&scenario) {
        String::new()
    } else {
        let test = scenario.strip_prefix(arm64::PREFIX).unwrap_or(scenario);
        format!(" prova={test}")
    };
    format!("kernel = /nova/kernel.elf\nparametri ={test}")
}

fn is_portable(scenario: &Scenario) -> bool {
    matches!(scenario.devices, Devices::Portable { .. })
}

/// Voce del menu della chiavetta che prova processore, memoria e kernel di un computer vero.
fn computer_tests() -> String {
    format!(
        "{}\n{PROGRAM_MODULE}{MANAGER_MODULE}",
        loader_start("computer-vero")
    )
}

/// Immagini del sistema da usare, non da provare.
const REAL: [&str; 2] = [scenario::REAL.name, scenario::PORTABLE.name];

fn is_real(scenario: &Scenario) -> bool {
    REAL.contains(&scenario.name)
}

fn add_modules(config: &mut String, programs: &[(&str, &str, &str)]) {
    for (_, path, name) in programs {
        add_module(config, path, name);
    }
}

fn add_module(config: &mut String, path: &str, name: &str) {
    let path = path.trim_start_matches("::");
    config.push_str(&format!("modulo = {name} {path}\n"));
}

/// Programmi del supporto di installazione: file, percorso e nome del modulo.
fn medium_programs(
    scenario: &Scenario,
    directory: &Path,
) -> Result<Vec<(PathBuf, &'static str, &'static str)>, Error> {
    use nova_supervision::rescue::{GRAPHICS, MODULE, READER};

    let find = |(name, path, module)| (directory.join(name), path, module);
    let mut programs: Vec<_> = MEDIUM_PROGRAMS.map(find).into();
    if !scenario.devices.has_assistant() {
        programs.push((directory.join(TEST_ASSISTANT), ASSISTANT_FILE, MODULE));
        return Ok(programs);
    }
    programs.extend(WINDOW_PROGRAMS.map(find));
    let mut others = std_library::programs(Architecture::X86_64)?.into_iter();
    let assistant = others.find(|(name, _)| *name == WINDOW_ASSISTANT);
    let (_, assistant) = assistant.ok_or("assistente non compilato")?;
    programs.push((assistant, ASSISTANT_FILE, MODULE));
    programs.push((
        std_library::graphics_server(Architecture::X86_64),
        GRAPHICS_FILE,
        GRAPHICS,
    ));
    programs.push((std_library::medium_voice()?, READER_FILE, READER));
    Ok(programs)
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

/// Al posto delle impronte del volume del sistema, che si conoscono solo quando è pronto. Con questo valore il sistema non
/// parte.
const UNSEALED: &str = "sistema=da-calcolare";

/// Copia in `target` il volume di avvio, legandolo al volume del sistema `volume`: partirà solo con quello.
pub(crate) fn seal(boot_image: &Path, volume: &Path, target: &Path) -> Result<(), Error> {
    let mut content = fs::read(volume)?;
    let seal = nova_sealed_volume::seal(&mut content);
    let seal = seal.ok_or("il volume del sistema non si può controllare")?;
    if content != fs::read(volume)? {
        return Err(format!("{} non contiene le sue impronte", volume.display()).into());
    }
    fs::copy(boot_image, target)?;
    let file = target.with_extension("conf");
    let mut count = 0;
    for path in [CONFIG_FILE, SLOT_LIMINE_FILE, OLD_LIMINE_FILE] {
        // Dipendono dal caricatore: quelle che mancano si saltano.
        let found = Command::new("mcopy")
            .args(["-n", "-o", "-i"])
            .args([target.as_os_str(), OsStr::new(path), file.as_os_str()])
            .output()
            .map_err(|error| format!("impossibile avviare mcopy: {error}"))?;
        if !found.status.success() {
            continue;
        }
        let text = fs::read_to_string(&file)?;
        if !text.contains(UNSEALED) {
            return Err(format!("{path} non prevede le impronte del volume").into());
        }
        fs::write(&file, text.replace(UNSEALED, &format!("sistema={seal}")))?;
        let args = [OsStr::new("-o"), file.as_os_str(), OsStr::new(path)];
        mtools("mcopy", target, args)?;
        count += 1;
    }
    if count == 0 {
        return Err("volume di avvio senza configurazione".into());
    }
    Ok(fs::remove_file(file)?)
}

/// Tronca il kernel in un volume di avvio.
pub(crate) fn damage_kernel(image: &Path) -> Result<(), Error> {
    let kernel = image.with_extension("elf");
    mtools(
        "mcopy",
        image,
        [OsStr::new(KERNEL_FILE), kernel.as_os_str()],
    )?;
    let file = File::options().write(true).open(&kernel)?;
    file.set_len(file.metadata()?.len() / 2)?;
    mtools(
        "mcopy",
        image,
        [
            OsStr::new("-o"),
            kernel.as_os_str(),
            OsStr::new(KERNEL_FILE),
        ],
    )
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

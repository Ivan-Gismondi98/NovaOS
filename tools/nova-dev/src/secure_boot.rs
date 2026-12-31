//! Avvio protetto con Secure Boot, provato con chiavi create apposta per ogni esecuzione. Decisione 0280.
//!
//! Le chiavi private stanno nella cartella temporanea della prova e si eliminano con essa. Nessuna entra nel
//! repository, in un'immagine o nel firmware di un computer vero.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use nova_boot_slots::Slot;

use crate::architecture::Architecture;
use crate::cli::VmOptions;
use crate::installed::{self, Part};
use crate::scenario::{Scenario, Second};
use crate::{Error, arm64, image, limine, vm};

/// Codice di OVMF che impone Secure Boot, dal pacchetto `ovmf` di Ubuntu 24.04.
const FIRMWARE: &str = "/usr/share/OVMF/OVMF_CODE_4M.secboot.fd";
/// Come sopra, per ARM64.
const ARM64_FIRMWARE: &str = "/usr/share/AAVMF/AAVMF_CODE.secboot.fd";
/// Proprietario delle chiavi nelle variabili del firmware: un identificatore qualsiasi.
const OWNER: &str = "4e4f5641-0000-4000-8000-000000000001";
/// Chiavi del firmware: quella del computer, quella che può cambiare gli elenchi e quella che firma i programmi.
const KEYS: [&str; 3] = ["PK", "KEK", "db"];
/// Firma programmi, ma il firmware non la conosce.
const STRANGER: &str = "sconosciuta";

/// Il firmware rifiuta un programma. È ciò che OVMF scrive quando la firma non va bene.
const DENIED: &str = "Access Denied";
const KERNEL_STARTED: &str = "kernel avviato";
const SELECTOR_STARTED: &str = "NOVA OS: avvio della versione";

/// Messaggi di `nova-system`.
const TRIAL_STARTED: &str = "Versione del sistema: 1.1.0, in prova";
const CONFIRMED: &str = "Versione confermata";

const LOADER_FILE: &str = "::/nova/avvio.efi";
const CONFIG_FILE: &str = "::/nova/limine.conf";
const KERNEL_FILE: &str = "/nova/kernel.elf";
const MODULE_FILE: &str = "/nova/sistema.elf";

/// Chiavi della prova e strumenti che le usano.
struct Signer {
    /// Percorso del programma di scelta nel suo volume.
    selector_file: &'static str,
    directory: PathBuf,
    enroller: PathBuf,
}

impl Signer {
    fn create(directory: &Path, output: &Path, architecture: Architecture) -> Result<Self, Error> {
        let directory = directory.join("chiavi");
        fs::create_dir(&directory)?;
        let signer = Self {
            selector_file: architecture.boot_file(),
            enroller: limine::enroller(output)?,
            directory,
        };
        for name in KEYS.into_iter().chain([STRANGER]) {
            quiet(
                Command::new("openssl")
                    .args(["req", "-new", "-x509", "-newkey", "rsa:2048", "-noenc"])
                    .args(["-sha256", "-days", "2", "-subj"])
                    .arg(format!("/CN=NOVA OS, chiave di prova {name}/"))
                    .arg("-keyout")
                    .arg(signer.key(name))
                    .arg("-out")
                    .arg(signer.certificate(name)),
            )?;
        }
        Ok(signer)
    }

    fn key(&self, name: &str) -> PathBuf {
        self.directory.join(format!("{name}.key"))
    }

    fn certificate(&self, name: &str) -> PathBuf {
        self.directory.join(format!("{name}.crt"))
    }

    /// Variabili del firmware con le chiavi della prova, e nessun'altra.
    fn write_variables(&self, template: &Path) -> Result<PathBuf, Error> {
        let output = self.directory.join("variabili.fd");
        let mut command = Command::new("virt-fw-vars");
        command.arg("--input").arg(template);
        command.arg("--output").arg(&output);
        for (option, name) in ["--set-pk", "--add-kek", "--add-db"].into_iter().zip(KEYS) {
            command.args([option, OWNER]).arg(self.certificate(name));
        }
        quiet(command.args(["--no-microsoft", "--secure-boot"]))?;
        Ok(output)
    }

    /// Firma un programma, e controlla la firma prima di usarlo.
    fn sign(&self, name: &str, source: &Path, output: &Path) -> Result<(), Error> {
        quiet(
            Command::new("sbsign")
                .arg("--key")
                .arg(self.key(name))
                .arg("--cert")
                .arg(self.certificate(name))
                .arg("--output")
                .args([output, source]),
        )?;
        quiet(
            Command::new("sbverify")
                .arg("--cert")
                .arg(self.certificate(name))
                .arg(output),
        )
    }

    /// Copia in `target` il volume del programma di scelta, che firma con la chiave indicata.
    fn sign_selector(&self, key: &str, unsigned: &Path, target: &Path) -> Result<(), Error> {
        let program = self.directory.join("scelta.efi");
        read(unsigned, self.selector_file, &program)?;
        let signed = self.directory.join("scelta-firmata.efi");
        self.sign(key, &program, &signed)?;
        fs::copy(unsigned, target)?;
        write(target, &signed, self.selector_file)
    }

    /// Lega Limine alla configurazione, e la configurazione ai file che nomina. Poi firma Limine.
    ///
    /// `change` può togliere qualcosa dalla configurazione prima della firma.
    fn protect(&self, volume: &Path, change: impl Fn(String) -> String) -> Result<(), Error> {
        let work = self.directory.join("volume");
        fs::create_dir_all(&work)?;
        let config = work.join("limine.conf");
        read(volume, CONFIG_FILE, &config)?;
        let text = with_hashes(&fs::read_to_string(&config)?, |path| {
            let file = work.join("file");
            read(volume, &format!("::{path}"), &file)?;
            blake2(&file)
        })?;
        fs::write(&config, change(text))?;
        write(volume, &config, CONFIG_FILE)?;

        let loader = work.join("limine.efi");
        read(volume, LOADER_FILE, &loader)?;
        quiet(
            Command::new(&self.enroller)
                .arg("enroll-config")
                .arg(&loader)
                .arg(blake2(&config)?),
        )?;
        let signed = work.join("limine-firmato.efi");
        self.sign(KEYS[2], &loader, &signed)?;
        write(volume, &signed, LOADER_FILE)
    }
}

/// Aggiunge a ogni file nominato dalla configurazione di Limine la sua impronta.
fn with_hashes(
    config: &str,
    mut hash: impl FnMut(&str) -> Result<String, Error>,
) -> Result<String, Error> {
    // I motivi di un rifiuto si leggono sulla seriale.
    let mut text = String::from("serial: yes\n");
    for line in config.lines() {
        text.push_str(line);
        if let Some((_, path)) = line.split_once("path: boot():") {
            text.push('#');
            text.push_str(&hash(path)?);
        }
        text.push('\n');
    }
    Ok(text)
}

/// Impronta con cui Limine controlla i file.
fn blake2(file: &Path) -> Result<String, Error> {
    // Il file passa dallo standard input, così il nome non compare nel risultato.
    let output = Command::new("b2sum")
        .stdin(fs::File::open(file)?)
        .output()
        .map_err(|error| format!("impossibile avviare b2sum: {error}"))?;
    let text = String::from_utf8(output.stdout)?;
    match text.split_ascii_whitespace().next() {
        Some(hash) if output.status.success() && hash.len() == 128 => Ok(hash.to_owned()),
        _ => Err(format!("b2sum non riuscito ({})", output.status).into()),
    }
}

/// Esegue uno strumento, e ne mostra i messaggi solo se fallisce.
fn quiet(command: &mut Command) -> Result<(), Error> {
    let name = command.get_program().display().to_string();
    let output = command.output().map_err(|error| {
        format!(
            "impossibile avviare {name}: {error}. Per questa prova servono i pacchetti openssl, sbsigntool e \
             python3-virt-firmware"
        )
    })?;
    if !output.status.success() {
        let messages = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{name} non riuscito ({}): {messages}", output.status).into());
    }
    Ok(())
}

fn read(volume: &Path, path: &str, target: &Path) -> Result<(), Error> {
    let options = [OsStr::new("-n"), OsStr::new("-o"), OsStr::new(path)];
    image::mtools(
        "mcopy",
        volume,
        options.into_iter().chain([target.as_os_str()]),
    )
}

fn write(volume: &Path, source: &Path, path: &str) -> Result<(), Error> {
    image::mtools(
        "mcopy",
        volume,
        [OsStr::new("-o"), source.as_os_str(), OsStr::new(path)],
    )
}

/// Cambia un byte a metà di un file del volume, senza cambiarne la lunghezza.
fn alter(signer: &Signer, volume: &Path, path: &str) -> Result<(), Error> {
    let file = signer.directory.join("alterato");
    read(volume, path, &file)?;
    let mut content = fs::read(&file)?;
    let middle = content.len() / 2;
    *content.get_mut(middle).ok_or("file vuoto")? ^= 1;
    fs::write(&file, content)?;
    write(volume, &file, path)
}

/// Posizione nel volume della seconda pagina di un file: la prima, con l'intestazione, può essere uguale ad altre.
fn find_page(volume: &[u8], file: &[u8]) -> Option<usize> {
    const PAGE: usize = 4096;
    let page = file.as_chunks::<PAGE>().0.get(1)?;
    let mut pages = volume.as_chunks::<PAGE>().0.iter();
    Some(pages.position(|found| found == page)? * PAGE)
}

/// Un disco che il computer deve rifiutare, in tutto o in parte.
struct Refusal {
    name: &'static str,
    part: Part,
    /// Contenuto della partizione.
    volume: PathBuf,
    /// Messaggi attesi, in ordine.
    expected: &'static [&'static str],
    /// Ciò che non deve partire.
    forbidden: &'static str,
}

/// Disco firmato, e ciò che serve per alterarlo.
struct Protected {
    /// Con cui avviarlo.
    options: VmOptions,
    signer: Signer,
    /// Volumi di avvio e del programma di scelta firmati, e quello non firmato.
    signed: PathBuf,
    selector: PathBuf,
    unsigned: PathBuf,
}

impl Protected {
    fn create(
        options: &VmOptions,
        directory: &Path,
        boot_image: &Path,
        programs: &[(&str, PathBuf)],
        second: Second,
        architecture: Architecture,
    ) -> Result<Self, Error> {
        let output = boot_image.parent().ok_or("immagine senza cartella")?;
        let signer = Signer::create(directory, output, architecture)?;
        let (firmware, variables) = match architecture {
            Architecture::X86_64 => (FIRMWARE, vm::UBUNTU_OVMF_VARS),
            Architecture::Arm64 => (ARM64_FIRMWARE, arm64::UBUNTU_FIRMWARE[1]),
        };
        let template = options.ovmf_vars.clone();
        let template = template.unwrap_or_else(|| variables.into());
        let options = VmOptions {
            ovmf_code: Some(firmware.into()),
            ovmf_vars: Some(signer.write_variables(&template)?),
            timeout: options.timeout,
            kvm: options.kvm,
            debugger: None,
        };
        let source = directory.join("avvio.img");
        fs::copy(boot_image, &source)?;
        let unsigned = image::selector_path(boot_image);
        // Il nome che `installed::create` cerca accanto a `source`.
        let selector = image::selector_path(&source);
        signer.sign_selector(KEYS[2], &unsigned, &selector)?;
        installed::create(
            directory,
            &source,
            programs,
            second,
            architecture,
            |volume| signer.protect(volume, |text| text),
        )?;
        let signed = installed::part_file(directory, Part::Boot(Slot::B));
        Ok(Self {
            options,
            signer,
            signed,
            selector,
            unsigned,
        })
    }
}

/// Prepara un disco firmato con la scrivania di [`Second::Unused`]. Restituisce le opzioni con cui avviarlo.
pub(crate) fn create(
    options: &VmOptions,
    directory: &Path,
    boot_image: &Path,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<VmOptions, Error> {
    let disk = Protected::create(
        options,
        directory,
        boot_image,
        programs,
        Second::Unused,
        architecture,
    )?;
    Ok(disk.options)
}

/// Prepara un disco con le due versioni firmate, prova che le alterazioni si rifiutano e lascia il disco intatto.
/// Restituisce le opzioni con cui avviarlo.
pub(crate) fn prepare(
    options: &VmOptions,
    directory: &Path,
    boot_image: &Path,
    scenario: &Scenario,
    programs: &[(&str, PathBuf)],
    architecture: Architecture,
) -> Result<VmOptions, Error> {
    let Protected {
        options,
        signer,
        signed,
        selector,
        unsigned,
    } = Protected::create(
        options,
        directory,
        boot_image,
        programs,
        Second::Signed,
        architecture,
    )?;
    let copy = |source: &Path, name: &str| -> Result<PathBuf, Error> {
        let target = directory.join(name);
        fs::copy(source, &target)?;
        Ok(target)
    };
    let system = Part::System(Slot::B);
    let system_volume = installed::part_file(directory, system);
    let plain_config = directory.join("senza-impronta.img");
    image::seal(boot_image, &system_volume, &plain_config)?;
    // Come se chi prepara la versione avesse dimenticato l'impronta del kernel.
    signer.protect(&plain_config, |text| {
        let lines = text.lines().map(|line| match line.split_once('#') {
            Some((path, _)) if path.ends_with(KERNEL_FILE) => path,
            _ => line,
        });
        lines.map(|line| format!("{line}\n")).collect()
    })?;
    let foreign = directory.join("estranea.scelta.img");
    signer.sign_selector(STRANGER, &unsigned, &foreign)?;

    let altered = |source: &Path, name: &str, path: &str| -> Result<PathBuf, Error> {
        let target = copy(source, name)?;
        alter(&signer, &target, path)?;
        Ok(target)
    };
    // Un byte del programma di un servizio, e uno dell'elenco delle impronte.
    let service = fs::read(directory.join("sistema/servizi/identita/programma"))?;
    let content = fs::read(&system_volume)?;
    let place = find_page(&content, &service).ok_or("programma assente dal volume")?;
    let list = nova_sealed_volume::content_length(content.len() as u64);
    let changed = |name: &str, position: usize| -> Result<PathBuf, Error> {
        let mut content = content.clone();
        *content.get_mut(position).ok_or("posizione errata")? ^= 1;
        let target = directory.join(name);
        fs::write(&target, content)?;
        Ok(target)
    };
    let second = Part::Boot(Slot::B);
    let inside = |path: &str| format!("::{path}");
    let refusals = [
        Refusal {
            name: "programma di scelta senza firma",
            part: Part::Selector,
            volume: unsigned.clone(),
            expected: &[DENIED],
            forbidden: SELECTOR_STARTED,
        },
        Refusal {
            name: "programma di scelta firmato da altri",
            part: Part::Selector,
            volume: foreign,
            expected: &[DENIED],
            forbidden: SELECTOR_STARTED,
        },
        Refusal {
            name: "programma di scelta alterato",
            part: Part::Selector,
            volume: altered(&selector, "alterata.scelta.img", signer.selector_file)?,
            expected: &[DENIED],
            forbidden: SELECTOR_STARTED,
        },
        // Il programma di scelta passa all'altra versione, la cui firma è buona.
        Refusal {
            name: "caricatore alterato",
            part: second,
            volume: altered(&signed, "caricatore.img", LOADER_FILE)?,
            expected: &[
                "NOVA OS: avvio della versione 1.1.0, posto B",
                "NOVA OS: avvio non riuscito (ACCESS_DENIED)",
                "NOVA OS: avvio della versione 1.0.0, posto A",
                "Versione del sistema: 1.0.0",
            ],
            forbidden: "Versione del sistema: 1.1.0",
        },
        Refusal {
            name: "configurazione alterata",
            part: second,
            volume: altered(&signed, "configurazione.img", CONFIG_FILE)?,
            expected: &["CHECKSUM MISMATCH FOR CONFIG FILE"],
            forbidden: KERNEL_STARTED,
        },
        Refusal {
            name: "kernel alterato",
            part: second,
            volume: altered(&signed, "kernel.img", &inside(KERNEL_FILE))?,
            expected: &["Blake2b hash for URI `boot():/nova/kernel.elf` does not match!"],
            forbidden: KERNEL_STARTED,
        },
        Refusal {
            name: "modulo alterato",
            part: second,
            volume: altered(&signed, "modulo.img", &inside(MODULE_FILE))?,
            expected: &["Blake2b hash for URI `boot():/nova/sistema.elf` does not match!"],
            forbidden: KERNEL_STARTED,
        },
        // Limine lo rifiuta solo se il firmware dichiara attivo Secure Boot.
        Refusal {
            name: "kernel senza impronta",
            part: second,
            volume: plain_config,
            expected: &[
                "Secure Boot is active and URI `boot():/nova/kernel.elf`",
                "has no",
            ],
            forbidden: KERNEL_STARTED,
        },
        // Da qui in poi controlla NOVA OS, quando legge.
        Refusal {
            name: "programma di un servizio alterato",
            part: system,
            volume: changed("programma.img", place)?,
            expected: &[TRIAL_STARTED, "Volume del sistema alterato: blocco"],
            forbidden: CONFIRMED,
        },
        Refusal {
            name: "impronte del volume alterate",
            part: system,
            volume: changed("impronte.img", list.ok_or("volume errato")? as usize)?,
            expected: &[
                TRIAL_STARTED,
                "Volume del sistema alterato: elenco delle impronte",
            ],
            forbidden: CONFIRMED,
        },
    ];
    let before = [
        (Part::State, installed::read_part(directory, Part::State)?),
        (Part::Data, installed::read_part(directory, Part::Data)?),
    ];
    let mut report = String::new();
    for refusal in &refusals {
        let content = installed::read_part(directory, refusal.part)?;
        installed::write_part(directory, refusal.part, &fs::read(&refusal.volume)?)?;
        let log = boot_image.with_extension("rifiuto.log");
        vm::expect_messages(
            &options,
            directory,
            &log,
            (boot_image, scenario),
            refusal.expected,
            refusal.forbidden,
        )
        .map_err(|error| format!("{}: {error}", refusal.name))?;
        report += &format!("== {}\n{}\n", refusal.name, vm::readable_log(&log)?);
        fs::remove_file(&log)?;
        installed::write_part(directory, refusal.part, &content)?;
        // Ogni avvio conta un tentativo, e quello che riesce scrive nel registro.
        for (part, content) in &before {
            installed::write_part(directory, *part, content)?;
        }
        eprintln!("Rifiutato: {}", refusal.name);
    }
    fs::write(boot_image.with_extension("rifiuti.txt"), report)?;
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_has_a_hash() {
        let config = limine::config(
            "kernel = /k.elf\nparametri = prova=a\nmodulo = uno /a.elf\nmodulo = due /b.elf\n",
            None,
        );
        let text = with_hashes(&config, |path| Ok(format!("<{path}>"))).unwrap();
        for line in [
            "path: boot():/k.elf#</k.elf>",
            "module_path: boot():/a.elf#</a.elf>",
            "module_path: boot():/b.elf#</b.elf>",
            "cmdline: prova=a",
        ] {
            assert!(text.lines().any(|other| other == line), "{line}");
        }
        assert_eq!(text.matches('#').count(), 3);
        assert!(with_hashes(&config, |_| Err("manca".into())).is_err());
    }
}

//! Scarica e verifica Limine, il loader usato finché NOVA non avrà il proprio.
//!
//! Versione e impronte sono fissate qui. Per aggiornarle si segue
//! docs/decisions/0003-limine.md, che spiega come controllare la firma del rilascio.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Error, image};

const VERSION: &str = "12.11.3";
const ARCHIVE_SHA256: &str = "1bd3116e73f58024abd4b288e6045aa5b2b74a3be5326820c7b06a0a9a6d30e6";
const PROGRAM_SHA256: &str = "fd626947031dda41f0c2f972c17d0efa8d703a4ca8098dbf10b9af55da564c68";
const PROGRAM: &str = "BOOTX64.EFI";

/// Percorso del loader per x86-64, scaricato in `target/nova/` solo se manca o è alterato.
pub(crate) fn program(output_dir: &Path) -> Result<PathBuf, Error> {
    let dir = output_dir.join(format!("limine-{VERSION}"));
    let program = dir.join(PROGRAM);
    if program.is_file() && sha256(&program)? == PROGRAM_SHA256 {
        return Ok(program);
    }

    eprintln!("Scarico Limine {VERSION}");
    fs::create_dir_all(&dir)?;
    let archive = dir.join("limine-binary.tar.gz");
    let url = format!(
        "https://github.com/Limine-Bootloader/Limine/releases/download/v{VERSION}/limine-binary.tar.gz"
    );
    download(&url, &archive)?;
    // L'archivio si apre solo dopo averne controllato l'impronta.
    verify(&archive, ARCHIVE_SHA256)?;
    image::execute(
        Command::new("tar")
            .args(["--extract", "--gzip", "--strip-components=1", "--file"])
            .arg(&archive)
            .arg("--directory")
            .arg(&dir)
            .arg(format!("limine-binary/{PROGRAM}")),
    )?;
    verify(&program, PROGRAM_SHA256)?;
    Ok(program)
}

/// Secondi in cui si può scegliere una voce del menu.
const MENU_SECONDS: u32 = 3;

/// Traduce la configurazione di `boot/nova-boot-loader` in quella di Limine. Con `has_menu` si può scegliere, per pochi
/// secondi, di vedere sullo schermo i messaggi del kernel.
pub(crate) fn config(content: &str, has_menu: bool) -> String {
    // Senza menu l'avvio è immediato.
    let seconds = if has_menu { MENU_SECONDS } else { 0 };
    let mut text = format!("timeout: {seconds}\neditor_enabled: no\n");
    text.push_str(&entry("NOVA OS", content, ""));
    if has_menu {
        let name = "NOVA OS, con i messaggi sullo schermo";
        text.push_str(&entry(name, content, " messaggi=schermo"));
    }
    text
}

/// Voce del menu. `options` si aggiunge ai parametri del kernel.
fn entry(name: &str, content: &str, options: &str) -> String {
    let position = if content.contains("posizione = fissa") {
        "no"
    } else {
        "yes"
    };
    // `kaslr` sposta il kernel a ogni avvio.
    let mut text = format!("\n/{name}\nprotocol: limine\nkaslr: {position}\n");
    for (key, value) in content.lines().filter_map(|line| line.split_once('=')) {
        let value = value.trim();
        let line = match (key.trim(), value.split_once(' ')) {
            ("kernel", _) => format!("path: boot():{value}\n"),
            ("parametri", _) => format!("cmdline: {}\n", format!("{value}{options}").trim()),
            ("schermo", _) => format!("resolution: {value}\n"),
            ("modulo", Some((name, path))) => {
                format!("module_path: boot():{path}\nmodule_string: {name}\n")
            }
            _ => continue,
        };
        text.push_str(&line);
    }
    text
}

/// Chi chiama deve poi controllare l'impronta con [`verify`].
pub(crate) fn download(url: &str, file: &Path) -> Result<(), Error> {
    image::execute(
        Command::new("curl")
            .args(["--proto", "=https", "--fail", "--location"])
            .args(["--silent", "--show-error"])
            .args(["--retry", "3", "--connect-timeout", "30"])
            // Un collegamento quasi fermo si interrompe, uno lento no.
            .args(["--speed-limit", "10000", "--speed-time", "60", "--output"])
            .arg(file)
            .arg(url),
    )
}

pub(crate) fn verify(file: &Path, expected: &str) -> Result<(), Error> {
    let actual = sha256(file)?;
    if actual != expected {
        return Err(format!(
            "impronta SHA-256 errata per {}: attesa {expected}, trovata {actual}",
            file.display()
        )
        .into());
    }
    Ok(())
}

pub(crate) fn sha256(file: &Path) -> Result<String, Error> {
    // Il file passa dallo standard input, così il nome non compare nel risultato.
    let output = Command::new("sha256sum")
        .stdin(fs::File::open(file)?)
        .output()
        .map_err(|error| format!("impossibile avviare sha256sum: {error}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    match text.split_ascii_whitespace().next() {
        Some(hash) if output.status.success() => Ok(hash.to_owned()),
        _ => Err(format!("sha256sum non riuscito ({})", output.status).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configurations_are_translated() {
        let text = config(
            "kernel = /k.elf\nparametri = prova=a volume=b\nmodulo = nome /m.elf\nposizione = fissa\n",
            false,
        );
        assert!(text.contains("\nkaslr: no\npath: boot():/k.elf\ncmdline: prova=a volume=b\n"));
        assert!(text.ends_with("module_path: boot():/m.elf\nmodule_string: nome\n"));
    }

    #[test]
    fn the_menu_can_show_kernel_messages() {
        let text = config("kernel = /k.elf\nparametri =\nmodulo = nome /m.elf\n", true);
        assert!(text.starts_with("timeout: 3\n"));
        assert_eq!(text.matches("module_string: nome\n").count(), 2);
        assert_eq!(text.matches("cmdline: \n").count(), 1);
        assert_eq!(text.matches("cmdline: messaggi=schermo\n").count(), 1);
    }

    #[test]
    fn altered_files_are_rejected() {
        let file = std::env::temp_dir().join(format!("nova-sha256-{}", std::process::id()));
        fs::write(&file, "abc").unwrap();
        // Valore di prova pubblicato nello standard FIPS 180-4.
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify(&file, expected).is_ok());
        fs::write(&file, "abd").unwrap();
        assert!(verify(&file, expected).is_err());
        fs::remove_file(&file).unwrap();
    }
}

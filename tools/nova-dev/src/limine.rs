//! Scarica e verifica Limine, il loader usato finché NOVA non avrà il proprio.
//!
//! Versione e impronte sono fissate qui. Per aggiornarle si segue
//! docs/decisions/0003-limine.md, che spiega come controllare la firma del rilascio.

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;

use nova_partition::{ALIGNMENT, SECTOR};

use crate::{Error, image};

const VERSION: &str = "12.11.3";
const ARCHIVE: &str = "limine-binary.tar.gz";
const ARCHIVE_SHA256: &str = "1bd3116e73f58024abd4b288e6045aa5b2b74a3be5326820c7b06a0a9a6d30e6";
/// Un file del rilascio e la sua impronta.
type File = (&'static str, &'static str);
const PROGRAM: File = (
    "BOOTX64.EFI",
    "fd626947031dda41f0c2f972c17d0efa8d703a4ca8098dbf10b9af55da564c68",
);
/// Come sopra, per ARM64.
const ARM64_PROGRAM: File = (
    "BOOTAA64.EFI",
    "daede28eb2d98b51855679860c75f87bcfce7b40374381900c0c30584619d591",
);
/// Programma per i computer senza firmware UEFI.
const OLD_PROGRAM: File = (
    "limine-bios.sys",
    "8a7007618388d8a5330dbc456f880b16942d43f3b6704b3421004476b76bb58f",
);
/// Ciò che lo carica: il primo settore del disco e poi il resto. Il rilascio lo contiene come testo, per il linguaggio C.
const OLD_START: File = (
    "limine-bios-hdd.h",
    "bc9d83d53baf9d1021f2107c5b143e4e5d0b151a5db4a821568e501392ba4bea",
);

/// Percorso del loader per x86-64, scaricato in `target/nova/` solo se manca o è alterato.
pub(crate) fn program(output_dir: &Path) -> Result<PathBuf, Error> {
    file(output_dir, PROGRAM)
}

/// Come [`program`], per ARM64.
pub(crate) fn arm64_program(output_dir: &Path) -> Result<PathBuf, Error> {
    file(output_dir, ARM64_PROGRAM)
}

/// Come [`program`], per i computer senza firmware UEFI.
pub(crate) fn old_program(output_dir: &Path) -> Result<PathBuf, Error> {
    file(output_dir, OLD_PROGRAM)
}

fn file(output_dir: &Path, (name, fingerprint): File) -> Result<PathBuf, Error> {
    let dir = output_dir.join(format!("limine-{VERSION}"));
    let program = dir.join(name);
    if program.is_file() && sha256(&program)? == fingerprint {
        return Ok(program);
    }

    let archive = dir.join(ARCHIVE);
    if !archive.is_file() || sha256(&archive)? != ARCHIVE_SHA256 {
        fetch(&dir)?;
    }
    extract(&dir, name)?;
    verify(&program, fingerprint)?;
    Ok(program)
}

fn fetch(dir: &Path) -> Result<(), Error> {
    eprintln!("Scarico Limine {VERSION}");
    fs::create_dir_all(dir)?;
    let archive = dir.join(ARCHIVE);
    let url = format!(
        "https://github.com/Limine-Bootloader/Limine/releases/download/v{VERSION}/{ARCHIVE}"
    );
    download(&url, &archive)?;
    // L'archivio si apre solo dopo averne controllato l'impronta.
    verify(&archive, ARCHIVE_SHA256)
}

/// Estrae un file dall'archivio già controllato.
fn extract(dir: &Path, name: &str) -> Result<(), Error> {
    image::execute(
        Command::new("tar")
            .args(["--extract", "--gzip", "--strip-components=1", "--file"])
            .arg(dir.join(ARCHIVE))
            .arg("--directory")
            .arg(dir)
            .arg(format!("limine-binary/{name}")),
    )
}

/// Strumento di Limine che scrive nel caricatore l'impronta della sua configurazione, compilato dallo stesso archivio.
pub(crate) fn enroller(output_dir: &Path) -> Result<PathBuf, Error> {
    let dir = output_dir.join(format!("limine-{VERSION}"));
    let archive = dir.join(ARCHIVE);
    if !archive.is_file() || sha256(&archive)? != ARCHIVE_SHA256 {
        fetch(&dir)?;
    }
    extract(&dir, "limine.c")?;
    let tool = dir.join("limine");
    image::execute(
        Command::new("cc")
            // La parte per i computer senza UEFI non serve.
            .args(["-O1", "-w", "-DLIMINE_NO_BIOS", "-o"])
            .arg(&tool)
            .arg(dir.join("limine.c")),
    )?;
    Ok(tool)
}

/// Fa partire un disco anche dai computer senza firmware UEFI, che ne eseguono il primo settore. Il resto occupa lo
/// spazio tra la tabella delle partizioni e la prima di esse.
pub(crate) fn add_old_start(output_dir: &Path, disk: &Path) -> Result<(), Error> {
    let text = fs::read_to_string(file(output_dir, OLD_START)?)?;
    let code = bytes(&text).ok_or("programma di avvio di Limine non riconosciuto")?;
    let mut disk = fs::File::options().read(true).write(true).open(disk)?;
    let mut sector = [0; SECTOR];
    disk.read_exact(&mut sector)?;
    let (sector, rest) = old_start(&sector, &code).ok_or("programma di avvio troppo grande")?;
    disk.seek(SeekFrom::Start(OLD_START_POSITION))?;
    disk.write_all(rest)?;
    disk.rewind()?;
    Ok(disk.write_all(&sector)?)
}

/// Dopo la tabella delle partizioni, che occupa 34 settori.
const OLD_START_POSITION: u64 = 34 * SECTOR as u64;

/// Nuovo primo settore, con le stesse partizioni, e ciò che segue la tabella.
fn old_start<'a>(sector: &[u8; SECTOR], code: &'a [u8]) -> Option<([u8; SECTOR], &'a [u8])> {
    /// Dove il primo settore indica la posizione del resto.
    const POSITION: usize = 0x1a4;
    /// Data scritta da alcuni sistemi, identificatore del disco e partizioni.
    const KEPT: [Range<usize>; 2] = [218..224, 440..510];
    let (first, rest) = code.split_first_chunk()?;
    if OLD_START_POSITION + rest.len() as u64 > ALIGNMENT * SECTOR as u64 {
        return None;
    }
    let mut new: [u8; SECTOR] = *first;
    new[POSITION..][..8].copy_from_slice(&OLD_START_POSITION.to_le_bytes());
    for part in KEPT {
        new[part.clone()].copy_from_slice(&sector[part]);
    }
    Some((new, rest))
}

/// Byte di una tabella scritta in linguaggio C, come `{ 0x01, 0x02 }`.
fn bytes(text: &str) -> Option<Vec<u8>> {
    let (_, content) = text.split_once('{')?;
    let (content, _) = content.split_once('}')?;
    let numbers = content.split(',').map(str::trim);
    numbers
        .filter(|number| !number.is_empty())
        .map(|number| u8::from_str_radix(number.strip_prefix("0x")?, 16).ok())
        .collect()
}

/// Secondi in cui si può scegliere una voce del menu.
const MENU_SECONDS: u32 = 3;

/// Traduce la configurazione di `boot/nova-boot-loader` in quella di Limine. Con `tests`, che è un'altra configurazione,
/// compare per pochi secondi un menu: si può scegliere di vedere i messaggi del kernel, oppure di provare il computer.
pub(crate) fn config(content: &str, tests: Option<&str>) -> String {
    // Senza menu l'avvio è immediato.
    let seconds = tests.map_or(0, |_| MENU_SECONDS);
    let mut text = format!("timeout: {seconds}\neditor_enabled: no\n");
    text.push_str(&entry("NOVA OS", content, ""));
    if let Some(tests) = tests {
        let on_screen = " messaggi=schermo";
        let name = "NOVA OS, con i messaggi sullo schermo";
        text.push_str(&entry(name, content, on_screen));
        text.push_str(&entry("Prove di questo computer", tests, on_screen));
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
    download_with("=https", url, file)
}

/// Come [`download`], con i protocolli indicati nella forma di `curl --proto`.
pub(crate) fn download_with(protocols: &str, url: &str, file: &Path) -> Result<(), Error> {
    image::execute(
        Command::new("curl")
            .args(["--proto", protocols, "--fail", "--location"])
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
            None,
        );
        assert!(text.contains("\nkaslr: no\npath: boot():/k.elf\ncmdline: prova=a volume=b\n"));
        assert!(text.ends_with("module_path: boot():/m.elf\nmodule_string: nome\n"));
    }

    #[test]
    fn the_menu_can_show_kernel_messages() {
        let text = config(
            "kernel = /k.elf\nparametri =\nmodulo = nome /m.elf\n",
            Some("kernel = /k.elf\nparametri = prova=a\nmodulo = altro /a.elf\n"),
        );
        assert!(text.starts_with("timeout: 3\n"));
        assert_eq!(text.matches("module_string: nome\n").count(), 2);
        assert_eq!(text.matches("cmdline: \n").count(), 1);
        assert_eq!(text.matches("cmdline: messaggi=schermo\n").count(), 1);
        assert!(text.contains("cmdline: prova=a messaggi=schermo\n"));
        assert_eq!(text.matches("module_string: altro\n").count(), 1);
    }

    #[test]
    fn the_old_start_keeps_the_partitions() {
        let mut sector = [7; SECTOR];
        sector[510..].copy_from_slice(&[0x55, 0xaa]);
        let mut code = vec![1; SECTOR + 100];
        code[510..512].copy_from_slice(&[0x55, 0xaa]);
        let (new, rest) = old_start(&sector, &code).unwrap();
        assert_eq!(new[..218], code[..218]);
        assert_eq!(new[440..], sector[440..]);
        assert_eq!(new[0x1a4..0x1ac], (34 * 512_u64).to_le_bytes());
        assert_eq!(rest, &code[SECTOR..]);
        // La prima partizione comincia dopo un MiB.
        assert!(old_start(&sector, &vec![1; 1 << 20]).is_none());
        assert!(old_start(&sector, &[1; 100]).is_none());
    }

    #[test]
    fn tables_in_c_are_read() {
        let text = "const uint8_t dati[] = {\n    0x00, 0xeb,\n    0x3c,\n};\n";
        assert_eq!(bytes(text), Some(vec![0, 0xeb, 0x3c]));
        assert_eq!(bytes("{ 0x100 }"), None);
        assert_eq!(bytes("0x01"), None);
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

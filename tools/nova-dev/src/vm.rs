//! Avvio di QEMU con il firmware OVMF.
//!
//! Non esiste ancora un'immagine avviabile di NOVA OS: la verifica riguarda solo il firmware.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs, io, process, thread};

use crate::Error;
use crate::cli::VmOptions;

const DEFAULT_QEMU: &str = "qemu-system-x86_64";
/// Percorsi del pacchetto `ovmf` di Ubuntu 24.04.
const UBUNTU_OVMF_CODE: &str = "/usr/share/OVMF/OVMF_CODE_4M.fd";
const UBUNTU_OVMF_VARS: &str = "/usr/share/OVMF/OVMF_VARS_4M.fd";
/// OVMF lo scrive sulla seriale quando passa il controllo alla prima voce di avvio.
const FIRMWARE_READY: &[u8] = b"BdsDxe: starting";
const POLL_INTERVAL: Duration = Duration::from_millis(100);
const LOG_TAIL_LINES: usize = 20;

pub(crate) fn run(options: &VmOptions) -> Result<(), Error> {
    let firmware = Firmware::locate(
        options
            .ovmf_code
            .clone()
            .or_else(|| env_path("NOVA_OVMF_CODE")),
        options
            .ovmf_vars
            .clone()
            .or_else(|| env_path("NOVA_OVMF_VARS")),
    )?;
    let qemu = env::var_os("NOVA_QEMU").unwrap_or_else(|| DEFAULT_QEMU.into());

    let work_dir = WorkDir::create()?;
    // Il firmware scrive nelle proprie variabili: si lavora su una copia, mai sull'originale.
    let vars = work_dir.0.join("vars.fd");
    let source = fs::read(&firmware.vars)
        .map_err(|error| format!("impossibile leggere {}: {error}", firmware.vars.display()))?;
    fs::write(&vars, source)?;
    let log = work_dir.0.join("serial.log");

    let child = Command::new(&qemu)
        .args(qemu_args(&firmware.code, &vars, &log)?)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|error| {
            format!(
                "impossibile avviare {}: {error}. Installa QEMU o indica l'eseguibile con NOVA_QEMU",
                qemu.display()
            )
        })?;

    let started = Instant::now();
    wait_for_firmware(Qemu(child), &log, options.timeout)?;
    println!(
        "Firmware UEFI avviato in QEMU dopo {:.1} s. Nessuna immagine di NOVA OS è stata avviata.",
        started.elapsed().as_secs_f32()
    );
    Ok(())
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name).map(PathBuf::from)
}

#[derive(Debug, PartialEq, Eq)]
struct Firmware {
    code: PathBuf,
    vars: PathBuf,
}

impl Firmware {
    /// Codice e variabili devono provenire dalla stessa build, quindi si indicano insieme.
    fn locate(code: Option<PathBuf>, vars: Option<PathBuf>) -> Result<Self, Error> {
        let firmware = match (code, vars) {
            (Some(code), Some(vars)) => Self { code, vars },
            (None, None) => Self {
                code: UBUNTU_OVMF_CODE.into(),
                vars: UBUNTU_OVMF_VARS.into(),
            },
            _ => return Err("indica insieme il codice e le variabili di OVMF".into()),
        };
        for file in [&firmware.code, &firmware.vars] {
            if !file.is_file() {
                return Err(format!(
                    "firmware OVMF non trovato: {}. Installa il pacchetto ovmf o indica i file \
                     con --ovmf-code e --ovmf-vars",
                    file.display()
                )
                .into());
            }
        }
        Ok(firmware)
    }
}

fn qemu_args(code: &Path, vars: &Path, log: &Path) -> Result<Vec<OsString>, Error> {
    let mut args: Vec<OsString> = [
        "-machine",
        "q35,accel=tcg",
        "-m",
        "256",
        // Nessun dispositivo implicito: in particolare, nessuna scheda di rete.
        "-nodefaults",
        "-display",
        "none",
        "-no-reboot",
    ]
    .map(OsString::from)
    .into();
    args.push("-drive".into());
    args.push(
        format!(
            "if=pflash,format=raw,unit=0,readonly=on,file={}",
            option_value(code)?
        )
        .into(),
    );
    args.push("-drive".into());
    args.push(format!("if=pflash,format=raw,unit=1,file={}", option_value(vars)?).into());
    args.push("-chardev".into());
    args.push(format!("file,id=serial0,path={}", option_value(log)?).into());
    args.push("-serial".into());
    args.push("chardev:serial0".into());
    Ok(args)
}

/// Nelle opzioni di QEMU la virgola separa i campi: in un valore va raddoppiata.
fn option_value(path: &Path) -> Result<String, Error> {
    let text = path
        .to_str()
        .ok_or_else(|| format!("il percorso non è UTF-8 valido: {}", path.display()))?;
    Ok(text.replace(',', ",,"))
}

fn wait_for_firmware(mut qemu: Qemu, log: &Path, timeout: Duration) -> Result<(), Error> {
    let started = Instant::now();
    loop {
        // Lo stato si legge prima del log, per non perdere le ultime righe di un processo concluso.
        let exit = qemu.0.try_wait()?;
        let output = read_log(log)?;
        if output
            .windows(FIRMWARE_READY.len())
            .any(|window| window == FIRMWARE_READY)
        {
            return Ok(());
        }
        if let Some(status) = exit {
            return Err(format!(
                "QEMU è terminato prima dell'avvio del firmware ({status}){}",
                log_tail(&output)
            )
            .into());
        }
        if started.elapsed() >= timeout {
            return Err(format!(
                "il firmware non si è avviato entro {} secondi{}",
                timeout.as_secs(),
                log_tail(&output)
            )
            .into());
        }
        thread::sleep(POLL_INTERVAL);
    }
}

fn read_log(log: &Path) -> io::Result<Vec<u8>> {
    match fs::read(log) {
        // QEMU crea il file dopo l'avvio.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        result => result,
    }
}

fn log_tail(output: &[u8]) -> String {
    let text = String::from_utf8_lossy(output);
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return ". La seriale è vuota".into();
    }
    let tail = &lines[lines.len().saturating_sub(LOG_TAIL_LINES)..];
    format!(". Ultime righe della seriale:\n{}", tail.join("\n"))
}

/// Processo QEMU, chiuso in ogni caso all'uscita: OVMF senza immagine non termina da solo.
struct Qemu(Child);

impl Drop for Qemu {
    fn drop(&mut self) {
        // Se il processo è già terminato non resta nulla da chiudere.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Cartella temporanea della singola esecuzione, eliminata all'uscita.
struct WorkDir(PathBuf);

impl WorkDir {
    fn create() -> Result<Self, Error> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path = env::temp_dir().join(format!("nova-vm-{}-{nanos}", process::id()));
        // create_dir fallisce se il percorso esiste già, quindi non si riusano cartelle altrui.
        fs::create_dir(&path)
            .map_err(|error| format!("impossibile creare {}: {error}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!(
                "avviso: impossibile eliminare {}: {error}",
                self.0.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firmware_files_must_be_given_together() {
        let error = Firmware::locate(Some("code.fd".into()), None).unwrap_err();
        assert!(error.to_string().contains("insieme"));
        assert!(Firmware::locate(None, Some("vars.fd".into())).is_err());
    }

    #[test]
    fn missing_firmware_is_reported_with_its_path() {
        let error = Firmware::locate(Some("manca-code.fd".into()), Some("manca-vars.fd".into()))
            .unwrap_err();
        assert!(error.to_string().contains("manca-code.fd"));
    }

    #[test]
    fn qemu_gets_read_only_code_and_no_default_devices() {
        let args = qemu_args(Path::new("a,b.fd"), Path::new("vars.fd"), Path::new("log")).unwrap();
        assert!(args.contains(&"-nodefaults".into()));
        assert!(args.contains(&"if=pflash,format=raw,unit=0,readonly=on,file=a,,b.fd".into()));
        assert!(args.contains(&"if=pflash,format=raw,unit=1,file=vars.fd".into()));
    }

    #[test]
    fn log_tail_keeps_only_the_last_lines() {
        let log: String = (0..50).map(|line| format!("riga {line}\n")).collect();
        let tail = log_tail(log.as_bytes());
        assert!(tail.contains("riga 49") && tail.contains("riga 30"));
        assert!(!tail.contains("riga 29"));
        assert!(log_tail(b"").contains("vuota"));
    }
}

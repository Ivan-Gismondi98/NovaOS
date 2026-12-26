//! Lettura degli argomenti della riga di comando.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

pub(crate) const USAGE: &str = "\
Uso: cargo nova <comando>

Comandi:
  check   Esegue formattazione, clippy e test, come la CI
  build   Compila il workspace
  test    Esegue i test del workspace
  image   Crea l'immagine FAT avviabile con il programma UEFI
  run     Crea l'immagine, la avvia in QEMU e controlla il messaggio di NOVA OS
  vm      Verifica che QEMU avvii il firmware UEFI (OVMF), senza immagine
  help    Mostra questo aiuto

Opzioni di run e vm:
  --ovmf-code <file>   Codice del firmware (oppure NOVA_OVMF_CODE)
  --ovmf-vars <file>   Variabili del firmware (oppure NOVA_OVMF_VARS)
  --timeout <secondi>  Attesa massima, predefinita 60

Opzione di run:
  --image <file>       Avvia un'immagine già pronta invece di crearla

Variabili di ambiente:
  NOVA_QEMU            Eseguibile di QEMU, predefinito qemu-system-x86_64";

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Help,
    Check,
    Build,
    Test,
    Image,
    Run(RunOptions),
    Vm(VmOptions),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct VmOptions {
    pub(crate) ovmf_code: Option<PathBuf>,
    pub(crate) ovmf_vars: Option<PathBuf>,
    pub(crate) timeout: Duration,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RunOptions {
    /// Immagine già pronta; se manca, viene creata.
    pub(crate) image: Option<PathBuf>,
    pub(crate) vm: VmOptions,
}

pub(crate) fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let name = args.next().ok_or("manca il comando")?;

    let command = match name.to_str() {
        Some("help" | "--help" | "-h") => Command::Help,
        Some("check") => Command::Check,
        Some("build") => Command::Build,
        Some("test") => Command::Test,
        Some("image") => Command::Image,
        Some("run") => return parse_vm(args, true),
        Some("vm") => return parse_vm(args, false),
        _ => return Err(format!("comando sconosciuto: {}", name.display())),
    };

    match args.next() {
        None => Ok(command),
        Some(extra) => Err(format!("argomento non previsto: {}", extra.display())),
    }
}

/// Legge le opzioni di `vm` e, con `run`, anche `--image`.
fn parse_vm(mut args: impl Iterator<Item = OsString>, run: bool) -> Result<Command, String> {
    let mut image = None;
    let mut options = VmOptions {
        ovmf_code: None,
        ovmf_vars: None,
        timeout: DEFAULT_TIMEOUT,
    };

    while let Some(option) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("manca il valore di {}", option.display()))
        };
        match option.to_str() {
            Some("--ovmf-code") => options.ovmf_code = Some(value()?.into()),
            Some("--ovmf-vars") => options.ovmf_vars = Some(value()?.into()),
            Some("--image") if run => image = Some(value()?.into()),
            Some("--timeout") => options.timeout = parse_timeout(&value()?)?,
            Some("--help" | "-h") => return Ok(Command::Help),
            _ => return Err(format!("opzione sconosciuta: {}", option.display())),
        }
    }
    Ok(if run {
        Command::Run(RunOptions { image, vm: options })
    } else {
        Command::Vm(options)
    })
}

fn parse_timeout(value: &OsString) -> Result<Duration, String> {
    value
        .to_str()
        .and_then(|text| text.parse::<u32>().ok())
        .filter(|seconds| *seconds > 0)
        .map(|seconds| Duration::from_secs(seconds.into()))
        .ok_or_else(|| {
            format!(
                "--timeout richiede un numero intero di secondi maggiore di zero, non {}",
                value.display()
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_text(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn parses_simple_commands() {
        assert_eq!(parse_text(&["check"]), Ok(Command::Check));
        assert_eq!(parse_text(&["build"]), Ok(Command::Build));
        assert_eq!(parse_text(&["test"]), Ok(Command::Test));
        assert_eq!(parse_text(&["image"]), Ok(Command::Image));
        assert_eq!(parse_text(&["--help"]), Ok(Command::Help));
    }

    #[test]
    fn parses_vm_options() {
        let parsed = parse_text(&[
            "vm",
            "--ovmf-code",
            "code.fd",
            "--ovmf-vars",
            "vars.fd",
            "--timeout",
            "5",
        ]);
        assert_eq!(
            parsed,
            Ok(Command::Vm(VmOptions {
                ovmf_code: Some("code.fd".into()),
                ovmf_vars: Some("vars.fd".into()),
                timeout: Duration::from_secs(5),
            }))
        );
    }

    #[test]
    fn only_run_accepts_an_image() {
        let parsed = parse_text(&["run", "--image", "nova.img", "--timeout", "5"]);
        assert_eq!(
            parsed,
            Ok(Command::Run(RunOptions {
                image: Some("nova.img".into()),
                vm: VmOptions {
                    ovmf_code: None,
                    ovmf_vars: None,
                    timeout: Duration::from_secs(5),
                },
            }))
        );
        assert!(parse_text(&["vm", "--image", "nova.img"]).is_err());
    }

    #[test]
    fn rejects_invalid_input() {
        for args in [
            &[][..],
            &["avvia"],
            &["check", "extra"],
            &["image", "extra"],
            &["run", "--image"],
            &["vm", "--disk", "x"],
            &["vm", "--timeout"],
            &["vm", "--timeout", "0"],
            &["vm", "--timeout", "-1"],
            &["vm", "--timeout", "presto"],
        ] {
            assert!(parse_text(args).is_err(), "{args:?}");
        }
    }
}

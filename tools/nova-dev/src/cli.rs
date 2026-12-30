//! Lettura degli argomenti della riga di comando.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use crate::image::Loader;
use crate::portable;
use crate::scenario::{self, Scenario};

const USAGE: &str = "\
Uso: cargo nova <comando>

Comandi:
  check      Esegue formattazione, clippy e test, come la CI
  build      Compila il workspace
  test       Esegue i test del workspace
  image      Crea l'immagine FAT avviabile di uno scenario
  run        Crea l'immagine, la avvia in QEMU e controlla il risultato
  desktop    Apre NOVA OS in una finestra, per usarlo
  debug      Avvia uno scenario fermo, in attesa di GDB
  usb        Crea l'immagine di una chiavetta con NOVA OS, da copiare
  scenarios  Esegue tutti gli scenari, in parallelo
  vm         Verifica che QEMU avvii il firmware UEFI (OVMF), senza immagine
  fuzz       Cerca errori con dati alterati, su Linux
  key        Crea la chiave con cui firmare i pacchetti
  sdk        Prepara nella cartella indicata il kit per scrivere applicazioni fuori dal repository
  package    Crea il pacchetto firmato di un'applicazione
  repository Crea l'indice firmato di una cartella di pacchetti
  release    Prepara i file di una nuova versione del sistema, senza pubblicarli
  engine     Compila il motore di NOVA Browser e ne prepara il pacchetto
  craft      Prepara il pacchetto di un'applicazione di ArtCraft
  claude-code  Scarica Claude Code e ne prepara il pacchetto per questo computer
  model      Scarica un modello linguistico e ne prepara il pacchetto per questo computer
  dependencies Controlla vulnerabilità, licenze e provenienza delle librerie
  fingerprints Scrive le impronte dei file del sistema, per confrontarle
  progress   Ricalcola la statistica di avanzamento del README
  help       Mostra questo aiuto

Uso di key, package e repository:
  cargo nova key <file>
  cargo nova change-key <cartella> --key <file della vecchia chiave> --new <nuova chiave pubblica>
  cargo nova package <cartella> --key <file> --output <file.nova>
  cargo nova repository <cartella> --key <file> --name <nome> --days <validità>

Uso di engine:
  cargo nova engine --key <file>
  cargo nova engine --test

Uso di craft:
  cargo nova craft <nome> --key <file>
  cargo nova craft <nome> --test

Uso di release:
  cargo nova release <cartella> --version <1.2.3> --key <file> [--days <validità, predefiniti 90>]
  cargo nova release <cartella> --version <1.2.3> --test
  Se la cartella contiene già l'immagine di quella versione, rinnova soltanto l'annuncio.
  Con --test usa la chiave di prova: il risultato non va pubblicato.

Uso di fuzz:
  cargo nova fuzz [--seconds <per bersaglio, predefiniti 60>] [--seed <numero>] [bersaglio...]
  cargo nova fuzz --repeat <file> <bersaglio>

Uso di desktop, con le opzioni di vm tranne --timeout:
  cargo nova desktop [--new | --update] [--usb] [--display <schermo di QEMU, predefinito gtk>]
  Utenti e file restano per la volta successiva. Con --new si ricomincia da un disco vuoto; con --update i programmi
  del sistema diventano quelli appena compilati, e utenti e file restano.
  Con --usb il sistema parte da una chiavetta simulata, come su un computer comune.

Uso di debug, con le opzioni di vm:
  cargo nova debug [--scenario <nome>] [--check]
  Mostra come collegare GDB da un altro terminale. Con --check prova da solo che funzioni.

Uso di usb:
  cargo nova usb --output <file.img> [--size <GiB, da 4, predefiniti 7>]
  Non scrive su nessuna chiavetta: crea solo il file.

Opzione di image e run:
  --scenario <nome>    Scenario da usare, predefinito avvio

Opzione di image, run e scenarios:
  --nova-loader        Prova il caricatore di NOVA OS al posto di Limine

Opzioni di run, scenarios e vm:
  --ovmf-code <file>   Codice del firmware (oppure NOVA_OVMF_CODE)
  --ovmf-vars <file>   Variabili del firmware (oppure NOVA_OVMF_VARS)
  --timeout <secondi>  Attesa massima, predefinita 60
  --kvm                Usa il processore reale con KVM invece dell'emulazione

Opzione di run:
  --image <file>       Avvia un'immagine già pronta invece di crearla

Variabili di ambiente:
  NOVA_QEMU            Eseguibile di QEMU, predefinito qemu-system-x86_64
  NOVA_QEMU_ARM64      Come sopra per gli scenari arm64-*, predefinito qemu-system-aarch64
  NOVA_ARM64_FIRMWARE_CODE e NOVA_ARM64_FIRMWARE_VARS: firmware degli scenari arm64-*";

/// Aiuto completo, con l'elenco degli scenari.
pub(crate) fn usage() -> String {
    let mut text = format!("{USAGE}\n\nScenari:");
    for scenario in scenario::ALL {
        text.push_str(&format!(
            "\n  {:<20} {}",
            scenario.name, scenario.description
        ));
    }
    text
}

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Help,
    Check,
    Build,
    Test,
    Image(&'static Scenario, Loader),
    Run(RunOptions),
    Desktop(DesktopOptions),
    Debug(DebugOptions),
    Usb(UsbOptions),
    Scenarios(VmOptions, Loader),
    Vm(VmOptions),
    Fuzz(FuzzOptions),
    /// File in cui scrivere una nuova chiave.
    Key(PathBuf),
    /// Prepara in questa cartella il kit per scrivere applicazioni.
    Kit(PathBuf),
    ChangeKey(ChangeKeyOptions),
    Package(PackageOptions),
    Repository(RepositoryOptions),
    Release(ReleaseOptions),
    /// Compila il motore di NOVA Browser e ne prepara il pacchetto, firmato con questa chiave o con quella di prova.
    Engine(Option<PathBuf>),
    /// Un'applicazione di ArtCraft, e la chiave. Senza, quella di prova.
    Craft(String, Option<PathBuf>),
    ClaudeCode,
    /// Il modello per l'intelligenza artificiale locale.
    Model,
    Dependencies,
    Fingerprints,
    /// Ricalcola la statistica del README.
    Progress,
    /// Cartella da cui rispondere a una richiesta HTTP. Lo usano solo gli scenari.
    Respond(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FuzzOptions {
    /// Durata per ogni bersaglio.
    pub(crate) seconds: u32,
    /// Con lo stesso seme le modifiche sono le stesse. Se manca, cambia ogni volta.
    pub(crate) seed: Option<u64>,
    /// File che ha causato un errore, da provare da solo.
    pub(crate) repeat: Option<PathBuf>,
    /// Bersagli da provare; se mancano, tutti.
    pub(crate) targets: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PackageOptions {
    /// Cartella dell'applicazione, con il manifesto.
    pub(crate) folder: PathBuf,
    pub(crate) key: PathBuf,
    pub(crate) output: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ChangeKeyOptions {
    /// Cartella dell'applicazione, con il manifesto da completare.
    pub(crate) folder: PathBuf,
    /// Chiave usata finora.
    pub(crate) key: PathBuf,
    /// Chiave pubblica di chi firmerà le prossime versioni.
    pub(crate) new: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RepositoryOptions {
    /// Cartella dei pacchetti, da pubblicare insieme all'indice.
    pub(crate) folder: PathBuf,
    pub(crate) key: PathBuf,
    pub(crate) name: String,
    /// Validità dell'indice, che va creato di nuovo prima della scadenza.
    pub(crate) days: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReleaseOptions {
    /// Cartella da pubblicare.
    pub(crate) folder: PathBuf,
    pub(crate) version: [u32; 3],
    /// Se manca si usa la chiave di prova.
    pub(crate) key: Option<PathBuf>,
    /// Validità dell'annuncio, che va rinnovato prima della scadenza.
    pub(crate) days: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct VmOptions {
    pub(crate) ovmf_code: Option<PathBuf>,
    pub(crate) ovmf_vars: Option<PathBuf>,
    pub(crate) timeout: Duration,
    /// Usa KVM. Gli scenari che richiedono un processore preciso restano in emulazione.
    pub(crate) kvm: bool,
    /// La macchina parte ferma e attende GDB su questo percorso.
    pub(crate) debugger: Option<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DebugOptions {
    pub(crate) scenario: &'static Scenario,
    /// Prova da solo che GDB funzioni, invece di attendere una persona.
    pub(crate) is_check: bool,
    pub(crate) vm: VmOptions,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RunOptions {
    pub(crate) scenario: &'static Scenario,
    /// Immagine già pronta; se manca, viene creata.
    pub(crate) image: Option<PathBuf>,
    pub(crate) loader: Loader,
    pub(crate) vm: VmOptions,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DesktopOptions {
    /// Elimina il disco della volta precedente.
    pub(crate) is_new: bool,
    /// Porta nel disco della volta precedente i programmi appena compilati.
    pub(crate) is_updated: bool,
    /// Il sistema è su una chiavetta.
    pub(crate) is_usb: bool,
    /// Valore dell'opzione `-display` di QEMU.
    pub(crate) display: String,
    pub(crate) vm: VmOptions,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct UsbOptions {
    pub(crate) output: PathBuf,
    /// Dimensione della chiavetta.
    pub(crate) gib: u64,
}

pub(crate) fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let name = args.next().ok_or("manca il comando")?;

    let command = match name.to_str() {
        Some("help" | "--help" | "-h") => Command::Help,
        Some("check") => Command::Check,
        Some("build") => Command::Build,
        Some("test") => Command::Test,
        Some("image") => return parse_options(Kind::Image, args),
        Some("run") => return parse_options(Kind::Run, args),
        Some("desktop") => return parse_options(Kind::Desktop, args),
        Some("debug") => return parse_options(Kind::Debug, args),
        Some("usb") => return parse_usb(args),
        Some("scenarios") => return parse_options(Kind::Scenarios, args),
        Some("vm") => return parse_options(Kind::Vm, args),
        Some("fuzz") => return parse_fuzz(args),
        Some("change-key") => return parse_change_key(args),
        Some("key") => Command::Key(args.next().ok_or("manca il file della chiave")?.into()),
        Some("sdk") => Command::Kit(args.next().ok_or("manca la cartella del kit")?.into()),
        Some("package") => return parse_package(args),
        Some("repository") => return parse_repository(args),
        Some("release") => return parse_release(args),
        Some("engine") => Command::Engine(signer(&mut args)?),
        Some("craft") => {
            let name = args.next().ok_or("manca il nome dell'applicazione")?;
            let name = name.into_string().map_err(|_| "nome non valido")?;
            Command::Craft(name, signer(&mut args)?)
        }
        Some("claude-code") => Command::ClaudeCode,
        Some("model") => Command::Model,
        Some("dependencies") => Command::Dependencies,
        Some("fingerprints") => Command::Fingerprints,
        Some("progress") => Command::Progress,
        Some("respond") => Command::Respond(args.next().ok_or("manca la cartella")?.into()),
        _ => return Err(format!("comando sconosciuto: {}", name.display())),
    };

    match args.next() {
        None => Ok(command),
        Some(extra) => Err(format!("argomento non previsto: {}", extra.display())),
    }
}

/// Comandi con opzioni.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Image,
    Run,
    Desktop,
    Debug,
    Scenarios,
    Vm,
}

/// Con quale chiave si firma un pacchetto: nessuna è quella di prova.
fn signer(args: &mut impl Iterator<Item = OsString>) -> Result<Option<PathBuf>, String> {
    let missing = "manca --key o --test";
    match args.next().ok_or(missing)?.to_str() {
        Some("--key") => {
            let key = args.next().ok_or("manca il file della chiave")?;
            Ok(Some(key.into()))
        }
        Some("--test") => Ok(None),
        _ => Err(missing.into()),
    }
}

fn parse_options(kind: Kind, mut args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut scenario = &scenario::DEFAULT;
    let mut image = None;
    let mut loader = Loader::Limine;
    let mut is_new = false;
    let mut is_updated = false;
    let mut is_usb = false;
    let mut is_check = false;
    // `sdl` chiude il mouse nella finestra: ingrandendola in WSL2 il puntatore resta nell'area di prima, e i clic
    // finiscono altrove.
    let mut display = String::from("gtk");
    let mut vm = VmOptions {
        ovmf_code: None,
        ovmf_vars: None,
        timeout: DEFAULT_TIMEOUT,
        kvm: false,
        debugger: None,
    };
    let takes_scenario = matches!(kind, Kind::Image | Kind::Run | Kind::Debug);
    let starts_vm = kind != Kind::Image;
    let takes_loader = matches!(kind, Kind::Image | Kind::Run | Kind::Scenarios);

    while let Some(option) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("manca il valore di {}", option.display()))
        };
        match option.to_str() {
            Some("--scenario") if takes_scenario => scenario = parse_scenario(&value()?)?,
            Some("--image") if kind == Kind::Run => image = Some(value()?.into()),
            Some("--nova-loader") if takes_loader => loader = Loader::Nova,
            Some("--ovmf-code") if starts_vm => vm.ovmf_code = Some(value()?.into()),
            Some("--ovmf-vars") if starts_vm => vm.ovmf_vars = Some(value()?.into()),
            Some("--check") if kind == Kind::Debug => is_check = true,
            Some("--new") if kind == Kind::Desktop => is_new = true,
            Some("--update") if kind == Kind::Desktop => is_updated = true,
            Some("--usb") if kind == Kind::Desktop => is_usb = true,
            Some("--display") if kind == Kind::Desktop => {
                display = value()?
                    .into_string()
                    .map_err(|_| "schermo di QEMU non valido")?;
            }
            Some("--timeout") if starts_vm && kind != Kind::Desktop => {
                vm.timeout = parse_timeout(&value()?)?
            }
            Some("--kvm") if starts_vm => vm.kvm = true,
            Some("--help" | "-h") => return Ok(Command::Help),
            _ => return Err(format!("opzione sconosciuta: {}", option.display())),
        }
    }
    if is_updated && (is_new || is_usb) {
        return Err("--update vale solo da solo: con --new e --usb non serve".into());
    }
    Ok(match kind {
        Kind::Image => Command::Image(scenario, loader),
        Kind::Run => Command::Run(RunOptions {
            scenario,
            image,
            loader,
            vm,
        }),
        Kind::Desktop => Command::Desktop(DesktopOptions {
            is_new,
            is_updated,
            is_usb,
            display,
            vm,
        }),
        Kind::Debug => Command::Debug(DebugOptions {
            scenario,
            is_check,
            vm,
        }),
        Kind::Scenarios => Command::Scenarios(vm, loader),
        Kind::Vm => Command::Vm(vm),
    })
}

fn parse_usb(mut args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut output = None;
    let mut gib = portable::DEFAULT_GIB;
    while let Some(option) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("manca il valore di {}", option.display()))
        };
        match option.to_str() {
            Some("--output") => output = Some(PathBuf::from(value()?)),
            Some("--size") => gib = parse_number(&value()?)?,
            _ => return Err(format!("opzione sconosciuta: {}", option.display())),
        }
    }
    let range = portable::MIN_GIB..=portable::MAX_GIB;
    if !range.contains(&gib) {
        return Err(format!(
            "la dimensione va da {} a {} GiB",
            range.start(),
            range.end()
        ));
    }
    let output = output.ok_or("manca --output")?;
    // Un dispositivo vero non va mai scritto da qui.
    if output.starts_with("/dev") {
        return Err("--output deve indicare un file, non un dispositivo".into());
    }
    Ok(Command::Usb(UsbOptions { output, gib }))
}

fn parse_fuzz(mut args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut options = FuzzOptions {
        seconds: 60,
        seed: None,
        repeat: None,
        targets: Vec::new(),
    };
    while let Some(argument) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("manca il valore di {}", argument.display()))
        };
        match argument.to_str() {
            Some("--seconds") => options.seconds = parse_number(&value()?)?,
            Some("--seed") => options.seed = Some(parse_number(&value()?)?),
            Some("--repeat") => options.repeat = Some(value()?.into()),
            Some(name) if !name.starts_with('-') => options.targets.push(name.into()),
            _ => return Err(format!("opzione sconosciuta: {}", argument.display())),
        }
    }
    if options.repeat.is_some() && options.targets.len() != 1 {
        return Err("--repeat richiede un solo bersaglio".into());
    }
    Ok(Command::Fuzz(options))
}

fn parse_number<T: std::str::FromStr>(value: &OsString) -> Result<T, String> {
    let number = value.to_str().and_then(|text| text.parse().ok());
    number.ok_or_else(|| format!("non è un numero valido: {}", value.display()))
}

fn parse_package(mut args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let folder = args.next().ok_or("manca la cartella dell'applicazione")?;
    let mut key = None;
    let mut output = None;
    while let Some(option) = args.next() {
        let target = match option.to_str() {
            Some("--key") => &mut key,
            Some("--output") => &mut output,
            _ => return Err(format!("opzione sconosciuta: {}", option.display())),
        };
        let value = args
            .next()
            .ok_or_else(|| format!("manca il valore di {}", option.display()))?;
        *target = Some(value.into());
    }
    Ok(Command::Package(PackageOptions {
        folder: folder.into(),
        key: key.ok_or("manca --key")?,
        output: output.ok_or("manca --output")?,
    }))
}

fn parse_change_key(mut args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let folder = args.next().ok_or("manca la cartella dell'applicazione")?;
    let (mut key, mut new) = (None, None);
    while let Some(option) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("manca il valore di {}", option.display()))?;
        match option.to_str() {
            Some("--key") => key = Some(value.into()),
            Some("--new") => new = value.into_string().ok(),
            _ => return Err(format!("opzione sconosciuta: {}", option.display())),
        }
    }
    Ok(Command::ChangeKey(ChangeKeyOptions {
        folder: folder.into(),
        key: key.ok_or("manca --key")?,
        new: new.ok_or("manca --new, o non è un testo")?,
    }))
}

fn parse_repository(mut args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let folder = args.next().ok_or("manca la cartella dei pacchetti")?;
    let (mut key, mut name, mut days) = (None, None, None);
    while let Some(option) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("manca il valore di {}", option.display()))?;
        match option.to_str() {
            Some("--key") => key = Some(value.into()),
            Some("--name") => name = value.into_string().ok(),
            Some("--days") => days = value.to_str().and_then(|text| text.parse().ok()),
            _ => return Err(format!("opzione sconosciuta: {}", option.display())),
        }
    }
    Ok(Command::Repository(RepositoryOptions {
        folder: folder.into(),
        key: key.ok_or("manca --key")?,
        name: name.ok_or("manca --name, o non è un testo")?,
        days: days.ok_or("manca --days, o non è un numero")?,
    }))
}

fn parse_release(mut args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let folder = args.next().ok_or("manca la cartella della versione")?;
    let (mut version, mut key, mut days, mut is_test) = (None, None, Some(90), false);
    while let Some(option) = args.next() {
        if option == "--test" {
            is_test = true;
            continue;
        }
        let value = args
            .next()
            .ok_or_else(|| format!("manca il valore di {}", option.display()))?;
        match option.to_str() {
            Some("--version") => version = value.to_str().and_then(parse_version),
            Some("--key") => key = Some(value.into()),
            Some("--days") => days = value.to_str().and_then(|text| text.parse().ok()),
            _ => return Err(format!("opzione sconosciuta: {}", option.display())),
        }
    }
    if is_test == key.is_some() {
        return Err("serve --key oppure --test".into());
    }
    Ok(Command::Release(ReleaseOptions {
        folder: folder.into(),
        version: version.ok_or("manca --version, o non è nella forma 1.2.3")?,
        key,
        days: days
            .filter(|days| *days > 0)
            .ok_or("--days non è un numero di giorni")?,
    }))
}

fn parse_version(text: &str) -> Option<[u32; 3]> {
    let numbers: Option<Vec<u32>> = text.split('.').map(|part| part.parse().ok()).collect();
    numbers?.try_into().ok()
}

fn parse_scenario(value: &OsString) -> Result<&'static Scenario, String> {
    value
        .to_str()
        .and_then(scenario::find)
        .ok_or_else(|| format!("scenario sconosciuto: {}", value.display()))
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
        assert_eq!(parse_text(&["progress"]), Ok(Command::Progress));
        assert_eq!(
            parse_text(&["image"]),
            Ok(Command::Image(&scenario::DEFAULT, Loader::Limine))
        );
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
            "--kvm",
        ]);
        assert_eq!(
            parsed,
            Ok(Command::Vm(VmOptions {
                ovmf_code: Some("code.fd".into()),
                ovmf_vars: Some("vars.fd".into()),
                timeout: Duration::from_secs(5),
                kvm: true,
                debugger: None,
            }))
        );
    }

    #[test]
    fn only_run_accepts_an_image() {
        let parsed = parse_text(&["run", "--image", "nova.img", "--timeout", "5"]);
        assert_eq!(
            parsed,
            Ok(Command::Run(RunOptions {
                scenario: &scenario::DEFAULT,
                image: Some("nova.img".into()),
                loader: Loader::Limine,
                vm: VmOptions {
                    ovmf_code: None,
                    ovmf_vars: None,
                    timeout: Duration::from_secs(5),
                    kvm: false,
                    debugger: None,
                },
            }))
        );
        assert!(parse_text(&["vm", "--image", "nova.img"]).is_err());
    }

    #[test]
    fn every_scenario_can_be_selected() {
        for scenario in scenario::ALL {
            assert_eq!(
                parse_text(&["image", "--scenario", scenario.name]),
                Ok(Command::Image(scenario, Loader::Limine))
            );
        }
    }

    #[test]
    fn parses_packages() {
        assert_eq!(
            parse_text(&["key", "firma"]),
            Ok(Command::Key("firma".into()))
        );
        assert_eq!(parse_text(&["engine", "--test"]), Ok(Command::Engine(None)));
        let key = Command::Engine(Some("chiave".into()));
        assert_eq!(parse_text(&["engine", "--key", "chiave"]), Ok(key));
        assert!(parse_text(&["engine", "chiave"]).is_err());
        assert_eq!(parse_text(&["claude-code"]), Ok(Command::ClaudeCode));
        let craft = Command::Craft("wordcraft".into(), None);
        assert_eq!(parse_text(&["craft", "wordcraft", "--test"]), Ok(craft));
        for wrong in [
            &["craft"][..],
            &["craft", "--test"],
            &["craft", "wordcraft"],
        ] {
            assert!(parse_text(wrong).is_err(), "{wrong:?}");
        }
        assert_eq!(parse_text(&["sdk", "kit"]), Ok(Command::Kit("kit".into())));
        assert_eq!(
            parse_text(&["package", "editor", "--output", "e.nova", "--key", "firma"]),
            Ok(Command::Package(PackageOptions {
                folder: "editor".into(),
                key: "firma".into(),
                output: "e.nova".into(),
            }))
        );
        assert_eq!(
            parse_text(&["change-key", "editor", "--key", "firma", "--new", "0a"]),
            Ok(Command::ChangeKey(ChangeKeyOptions {
                folder: "editor".into(),
                key: "firma".into(),
                new: "0a".into(),
            }))
        );
    }

    #[test]
    fn parses_fuzzing() {
        assert_eq!(
            parse_text(&["fuzz", "--seconds", "5", "rete", "usb", "--seed", "7"]),
            Ok(Command::Fuzz(FuzzOptions {
                seconds: 5,
                seed: Some(7),
                repeat: None,
                targets: vec!["rete".into(), "usb".into()],
            }))
        );
    }

    #[test]
    fn rejects_invalid_input() {
        for args in [
            &[][..],
            &["avvia"],
            &["check", "extra"],
            &["image", "extra"],
            &["image", "--timeout", "5"],
            &["image", "--kvm"],
            &["run", "--image"],
            &["run", "--scenario", "altro"],
            &["scenarios", "--scenario", "avvio"],
            &["vm", "--disk", "x"],
            &["vm", "--timeout"],
            &["vm", "--timeout", "0"],
            &["vm", "--timeout", "-1"],
            &["vm", "--timeout", "presto"],
            &["key"],
            &["sdk"],
            &["key", "uno", "due"],
            &["change-key", "editor", "--key", "firma"],
            &["package", "editor", "--key", "firma"],
            &["package", "editor", "--output", "e.nova"],
            &["package", "editor", "--key"],
            &["fuzz", "--seconds", "molti"],
            &["fuzz", "--altro"],
            &["fuzz", "--repeat", "file"],
        ] {
            assert!(parse_text(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn a_person_chooses_a_new_disk_and_a_display() {
        let read = |args: &[&str]| parse(args.iter().map(OsString::from));
        let Ok(Command::Desktop(options)) = read(&["desktop"]) else {
            panic!("comando non riconosciuto");
        };
        assert!(!options.is_new);
        assert_eq!(options.display, "gtk");
        let args = ["desktop", "--new", "--kvm", "--display", "vnc=:1"];
        let Ok(Command::Desktop(options)) = read(&args) else {
            panic!("opzioni non riconosciute");
        };
        assert!(options.is_new && options.vm.kvm);
        assert_eq!(options.display, "vnc=:1");
        assert!(read(&["desktop", "--timeout", "5"]).is_err());
        assert!(read(&["run", "--new"]).is_err());
        assert!(read(&["desktop", "--update", "--new"]).is_err());
        assert!(read(&["desktop", "--update"]).is_ok());
    }

    #[test]
    fn a_release_needs_a_key_or_an_explicit_test() {
        let parse = |text: &str| parse(text.split(' ').map(OsString::from));
        let options = |key: Option<&str>, days| ReleaseOptions {
            folder: "uscita".into(),
            version: [1, 20, 3],
            key: key.map(PathBuf::from),
            days,
        };
        assert_eq!(
            parse("release uscita --version 1.20.3 --key chiave"),
            Ok(Command::Release(options(Some("chiave"), 90)))
        );
        assert_eq!(
            parse("release uscita --test --days 7 --version 1.20.3"),
            Ok(Command::Release(options(None, 7)))
        );
        for wrong in [
            "release",
            "release uscita --version 1.20.3",
            "release uscita --version 1.20.3 --test --key chiave",
            "release uscita --version 1.20 --test",
            "release uscita --version 1.20.3 --test --days 0",
            "release uscita --version 1.20.3 --test --altro x",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_portable_disk_is_always_a_file() {
        let read = |args: &[&str]| parse(args.iter().map(OsString::from));
        let expected = UsbOptions {
            output: "chiavetta.img".into(),
            gib: 7,
        };
        let found = read(&["usb", "--output", "chiavetta.img"]);
        assert_eq!(found, Ok(Command::Usb(expected)));
        for wrong in [
            &["usb"][..],
            &["usb", "--output", "/dev/sdb"],
            &["usb", "--output", "chiavetta.img", "--size", "3"],
        ] {
            assert!(read(wrong).is_err(), "{wrong:?}");
        }
        let desktop = read(&["desktop", "--usb"]);
        assert!(matches!(desktop, Ok(Command::Desktop(options)) if options.is_usb));
    }
}

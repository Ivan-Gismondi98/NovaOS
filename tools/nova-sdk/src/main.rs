//! Il programma `nova-sdk`: un comando per ogni passo, dal progetto vuoto al pacchetto firmato.

#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use nova_app_manifest::{Manifest, Processor};
use nova_sdk::kit::Kit;
use nova_sdk::project::{self, TEMPLATES};
use nova_sdk::{Error, package};

const HELP: &str = "\
Uso: nova-sdk <comando>

  new <cartella> [--template <modello>]   crea un progetto
  test [cartella] [--online]              esegue le prove del progetto su questo computer
  build [cartella] [--processor <processore>] [--online]
                                          compila l'applicazione per NOVA OS
  doc [cartella] [--online]               prepara la documentazione delle librerie
  key <file>                              crea la chiave con cui firmare i pacchetti
  package [cartella] --key <file> [--processor <processore>] [--output <file>] [--online]
                                          compila l'applicazione e ne crea il pacchetto
  change-key <cartella> --key <file> --new <chiave pubblica>
                                          cede l'applicazione a una nuova chiave

Senza una cartella vale quella in cui ti trovi. Senza --online si usano solo le librerie del kit, e la
rete non serve. Il processore è x86-64 o arm64; se manca vale quello di applicazione.txt, e altrimenti x86-64.";

/// Argomenti di un comando.
#[derive(Default)]
struct Arguments {
    folder: Option<PathBuf>,
    template: Option<String>,
    key: Option<PathBuf>,
    new: Option<String>,
    output: Option<PathBuf>,
    processor: Option<Processor>,
    is_online: bool,
}

impl Arguments {
    /// `allowed` sono le opzioni di questo comando.
    fn parse(
        mut arguments: impl Iterator<Item = OsString>,
        allowed: &[&str],
    ) -> Result<Self, Error> {
        let mut found = Self::default();
        while let Some(argument) = arguments.next() {
            let text = argument.to_str().unwrap_or_default();
            if text.starts_with('-') && !allowed.contains(&text) {
                return Err(format!("opzione sconosciuta: {text}").into());
            }
            let mut value = || {
                let value = arguments.next();
                value.ok_or_else(|| format!("manca il valore di {text}"))
            };
            let read = |value: OsString| value.into_string().map_err(|_| "testo non leggibile");
            match text {
                "--online" => found.is_online = true,
                "--template" => found.template = Some(read(value()?)?),
                "--new" => found.new = Some(read(value()?)?),
                "--processor" => {
                    let name = read(value()?)?;
                    let processor = Processor::from_name(&name);
                    let processor = processor.ok_or_else(|| {
                        format!("processore sconosciuto: {name}. Ci sono x86-64 e arm64")
                    })?;
                    found.processor = Some(processor);
                }
                "--key" => found.key = Some(value()?.into()),
                "--output" => found.output = Some(value()?.into()),
                _ if found.folder.is_none() => found.folder = Some(argument.into()),
                _ => return Err(format!("argomento non previsto: {text}").into()),
            }
        }
        Ok(found)
    }

    fn folder(&self) -> &Path {
        self.folder.as_deref().unwrap_or(Path::new("."))
    }

    fn key(&self) -> Result<&Path, Error> {
        Ok(self.key.as_deref().ok_or("manca --key <file>")?)
    }
}

fn run(mut arguments: impl Iterator<Item = OsString>) -> Result<(), Error> {
    let command = arguments.next().unwrap_or_default();
    match command.to_str().unwrap_or_default() {
        "" | "help" | "--help" | "-h" => println!("{HELP}"),
        "new" => {
            let arguments = Arguments::parse(arguments, &["--template"])?;
            let name = arguments.template.as_deref().unwrap_or(TEMPLATES[0].name);
            let mut templates = TEMPLATES.iter();
            let template = templates.find(|template| template.name == name);
            let template = template.ok_or_else(|| {
                let names = TEMPLATES
                    .each_ref()
                    .map(|template| format!("  {}: {}", template.name, template.description));
                format!("modello sconosciuto. Ci sono:\n{}", names.join("\n"))
            })?;
            let folder = arguments.folder.as_deref();
            let folder = folder.ok_or("indica la cartella del nuovo progetto")?;
            project::create(&Kit::find()?, folder, template)?;
            println!(
                "Progetto creato in {}. Completa applicazione.txt, poi usa `nova-sdk build`.",
                folder.display()
            );
        }
        "test" => {
            let arguments = Arguments::parse(arguments, &["--online"])?;
            project::test(&Kit::find()?, arguments.folder(), arguments.is_online)?;
        }
        "build" => {
            let arguments = Arguments::parse(arguments, &["--processor", "--online"])?;
            let manifest = project::manifest(arguments.folder())?;
            let processor = arguments.processor.unwrap_or(manifest.processor);
            let kit = Kit::find()?;
            let folder = project::build(&kit, arguments.folder(), processor, arguments.is_online)?;
            println!("Applicazione pronta in {}", folder.display());
        }
        "doc" => {
            let arguments = Arguments::parse(arguments, &["--online"])?;
            let kit = Kit::find()?;
            let page = project::document(&kit, arguments.folder(), arguments.is_online)?;
            println!("Documentazione in {}", page.display());
        }
        "key" => {
            let arguments = Arguments::parse(arguments, &[])?;
            let path = arguments.folder.as_deref();
            package::create_key(path.ok_or("manca il file della chiave")?)?;
        }
        "package" => {
            let arguments =
                Arguments::parse(arguments, &["--key", "--processor", "--output", "--online"])?;
            // Prima di compilare, che può richiedere minuti.
            package::read_key(arguments.key()?)?;
            let manifest = project::manifest(arguments.folder())?;
            let processor = arguments.processor.unwrap_or(manifest.processor);
            let kit = Kit::find()?;
            let folder = project::build(&kit, arguments.folder(), processor, arguments.is_online)?;
            let output = arguments.output.clone().unwrap_or_else(|| {
                let Manifest { name, version, .. } = &manifest;
                // I due pacchetti della stessa versione stanno nella stessa cartella.
                let processor = match processor {
                    Processor::X86_64 => "",
                    Processor::Arm64 => "-arm64",
                };
                format!("{name}-{version}{processor}.nova").into()
            });
            package::create(&folder, arguments.key()?, &output)?;
        }
        "change-key" => {
            let arguments = Arguments::parse(arguments, &["--key", "--new"])?;
            let new = arguments.new.as_deref();
            let new = new.ok_or("manca --new <chiave pubblica>")?;
            package::change_key(arguments.folder(), arguments.key()?, new)?;
        }
        other => return Err(format!("comando sconosciuto: {other}\n\n{HELP}").into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("errore: {error}");
            ExitCode::FAILURE
        }
    }
}

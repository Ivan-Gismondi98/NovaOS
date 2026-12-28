//! Shell di NOVA OS: brush, compatibile con bash. Per ora esegue script; non si usa ancora dal vivo.
//!
//! `brush FILE [ARGOMENTI]` esegue uno script, `brush -c COMANDI [NOME [ARGOMENTI]]` i comandi indicati.

#![forbid(unsafe_code)]

mod launcher;

use std::path::Path;
use std::process::ExitCode;

use brush_builtins::{BuiltinSet, ShellBuilderExt};
use brush_core::Shell;
use brush_core::extensions::{DefaultErrorFormatter, DefaultTaskSpawner, ShellExtensionsImpl};
#[cfg(target_os = "nova")]
use nova_getrandom as _;

use launcher::Launcher;

type Extensions = ShellExtensionsImpl<DefaultErrorFormatter, Launcher, DefaultTaskSpawner>;

const NAME: &str = "brush";
const USAGE: &str = "Uso: brush FILE [ARGOMENTI]\n     brush -c COMANDI [NOME [ARGOMENTI]]";
/// Gli stessi codici di bash.
const FAILURE: u8 = 1;
const MISUSE: u8 = 2;
const NOT_FOUND: u8 = 127;

enum Source {
    File(String),
    Commands(String),
}

struct Request {
    source: Source,
    name: String,
    arguments: Vec<String>,
}

impl Request {
    fn new(mut arguments: impl Iterator<Item = String>) -> Option<Self> {
        let first = arguments.next()?;
        let (source, name) = if first == "-c" {
            let commands = arguments.next()?;
            let name = arguments.next().unwrap_or_else(|| NAME.into());
            (Source::Commands(commands), name)
        } else {
            let file = if first == "--" {
                arguments.next()?
            } else {
                first
            };
            if file.is_empty() || file.starts_with('-') {
                return None;
            }
            (Source::File(file.clone()), file)
        };
        Some(Self {
            source,
            name,
            arguments: arguments.collect(),
        })
    }
}

fn main() -> ExitCode {
    let Some(request) = Request::new(std::env::args().skip(1)) else {
        eprintln!("{USAGE}");
        return MISUSE.into();
    };
    if let Source::File(file) = &request.source
        && !Path::new(file).exists()
    {
        eprintln!("{NAME}: {file}: file assente");
        return NOT_FOUND.into();
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("{NAME}: {error}");
            return FAILURE.into();
        }
    };
    match runtime.block_on(run(request)) {
        // Senza attendere i comandi avviati con `&`, come bash.
        Ok(code) => std::process::exit(code.into()),
        Err(error) => {
            eprintln!("{NAME}: {error}");
            FAILURE.into()
        }
    }
}

async fn run(request: Request) -> Result<u8, brush_core::Error> {
    let mut shell = Shell::builder_with_extensions::<Extensions>()
        .default_builtins(BuiltinSet::BashMode)
        .shell_name(request.name)
        .shell_args(request.arguments.clone())
        .command_string_mode(matches!(request.source, Source::Commands(_)))
        .build()
        .await?;
    let result = match request.source {
        Source::Commands(commands) => shell.run_dash_c_command(commands).await?,
        Source::File(file) => shell.run_script(file, request.arguments.iter()).await?,
    };
    Ok(result.exit_code.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(arguments: &[&str]) -> Option<Request> {
        Request::new(arguments.iter().map(|argument| (*argument).to_owned()))
    }

    #[test]
    fn arguments_are_those_of_bash() {
        let script = request(&["prova.sh", "-x", "due"]).unwrap();
        assert!(matches!(script.source, Source::File(file) if file == "prova.sh"));
        assert_eq!(script.name, "prova.sh");
        assert_eq!(script.arguments, ["-x", "due"]);

        let commands = request(&["-c", "echo", "nome", "uno"]).unwrap();
        assert!(matches!(commands.source, Source::Commands(commands) if commands == "echo"));
        assert_eq!(commands.name, "nome");
        assert_eq!(commands.arguments, ["uno"]);
        assert_eq!(request(&["-c", "echo"]).unwrap().name, NAME);
    }

    #[test]
    fn unknown_uses_are_refused() {
        for arguments in [&[][..], &["-c"], &["-e", "prova.sh"], &[""], &["--"]] {
            assert!(request(arguments).is_none(), "{arguments:?}");
        }
    }
}

//! Strumento di sviluppo di NOVA OS, richiamabile con `cargo nova`.

#![forbid(unsafe_code)]

mod cargo;
mod cli;
mod vm;

use std::process::ExitCode;

use cli::Command;

/// Errore già pronto per essere mostrato a chi usa lo strumento.
type Error = Box<dyn std::error::Error>;

fn main() -> ExitCode {
    let command = match cli::parse(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("errore: {message}\n\n{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };

    let result = match command {
        Command::Help => {
            println!("{}", cli::USAGE);
            Ok(())
        }
        Command::Check => cargo::run_all(cargo::CHECK),
        Command::Build => cargo::run_all(cargo::BUILD),
        Command::Test => cargo::run_all(cargo::TEST),
        Command::Vm(options) => vm::run(&options),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("errore: {error}");
            ExitCode::FAILURE
        }
    }
}

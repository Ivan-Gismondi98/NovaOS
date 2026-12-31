//! Strumento di sviluppo di NOVA OS, richiamabile con `cargo nova`.

#![forbid(unsafe_code)]

mod architecture;
mod arm64;
mod backups;
mod cargo;
mod check;
mod claude_code;
mod cli;
mod components;
mod crafts;
mod debugger;
mod dependencies;
mod desktop;
mod disk;
mod encrypted;
mod engine;
mod external;
mod fingerprints;
mod firmware;
mod fuzz;
mod host_text;
mod hotplug;
mod image;
mod input;
mod installation;
mod installed;
mod intelligence;
mod interaction;
mod interactive;
mod known_cards;
mod limine;
mod linux;
mod local_store;
mod messages;
mod modules;
mod natural_voice;
mod network;
mod portable;
mod preferences;
mod progress;
mod qmp;
mod refresh;
mod release;
mod repairs;
mod repository;
mod scenario;
mod screen;
mod sdk;
mod secure_boot;
mod sharing;
mod sound;
mod std_library;
mod suspension;
mod timing;
mod ubuntu;
mod usb;
mod vm;
mod volume;
mod wifi;
mod windows;
mod writings;

use std::process::ExitCode;

use cli::Command;

/// Errore già pronto per essere mostrato a chi usa lo strumento.
type Error = Box<dyn std::error::Error>;
use nova_sdk::package;

fn main() -> ExitCode {
    let command = match cli::parse(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("errore: {message}\n\n{}", cli::usage());
            return ExitCode::from(2);
        }
    };

    let result = match command {
        Command::Help => {
            println!("{}", cli::usage());
            Ok(())
        }
        Command::Check => cargo::run_all(cargo::CHECK),
        Command::Build => cargo::run_all(cargo::BUILD),
        Command::Test => cargo::run_all(cargo::TEST),
        Command::Image(scenario, loader) => image::create_with(scenario, loader)
            .map(|path| println!("Immagine creata: {}", path.display())),
        Command::Run(options) => run(&options),
        Command::Desktop(options) => interactive::run(&options),
        Command::Debug(options) => debugger::run(options),
        Command::Usb(options) => portable::run(&options),
        Command::Scenarios(options, loader) => scenario::run_all(&options, loader),
        Command::Vm(options) => vm::run(&options),
        Command::Fuzz(options) => fuzz::run(&options),
        Command::Key(path) => package::create_key(&path),
        Command::ChangeKey(options) => {
            package::change_key(&options.folder, &options.key, &options.new)
        }
        Command::Kit(folder) => sdk::create(&folder),
        Command::Package(options) => {
            package::create(&options.folder, &options.key, &options.output)
        }
        Command::Repository(options) => repository::create(&options),
        Command::Release(options) => release::create(&options),
        Command::Craft(name, key) => crafts::create(&name, key.as_deref()),
        Command::ClaudeCode => claude_code::create(),
        Command::Model => intelligence::create(),
        Command::Engine(key) => engine::create(key.as_deref()),
        Command::Dependencies => dependencies::check(),
        Command::Fingerprints => fingerprints::print(),
        Command::Progress => progress::update(),
        Command::Respond(folder) => repository::respond(&folder),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("errore: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Prova completa: crea l'immagine, se non è indicata, e la avvia.
fn run(options: &cli::RunOptions) -> Result<(), Error> {
    let image = match &options.image {
        Some(image) => image.clone(),
        None => image::create_with(options.scenario, options.loader)?,
    };
    let message = vm::boot(&options.vm, options.scenario, &image)?;
    println!("{message}");
    Ok(())
}

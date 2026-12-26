//! Kernel di NOVA OS.
//!
//! Oggi riceve i dati di avvio, li controlla, scrive un messaggio sulla seriale e si ferma. Non
//! gestisce ancora eccezioni, memoria, processi o dispositivi.

#![no_std]
#![no_main]

#[macro_use]
mod console;
mod entry;
mod limine;
mod panic;

use nova_boot_protocol::{BootInfo, RegionKind};
use nova_hal::Outcome;

/// Primo codice Rust eseguito, chiamato da [`entry`] sullo stack del kernel.
fn kernel_main() -> ! {
    console::init();
    // Il loader può aver lasciato una riga a metà.
    println!("");
    // tools/nova-dev cerca queste righe: vanno cambiate insieme.
    println!("NOVA OS {}: kernel avviato", env!("CARGO_PKG_VERSION"));

    let raw = match limine::boot_info() {
        Ok(raw) => raw,
        Err(error) => panic!("loader non compatibile: {error:?}"),
    };
    let info = match raw.validate() {
        Ok(info) => info,
        Err(error) => panic!("dati di avvio non validi: {error:?}"),
    };
    let memory = info.memory();
    println!(
        "Memoria: {} aree, {} KiB liberi",
        memory.iter().count(),
        memory.total(RegionKind::Usable) / 1024
    );

    match requested_test(&info) {
        None => {
            println!("Nessun'altra attività: il kernel si ferma.");
            nova_hal::halt()
        }
        Some(name) => run_test(name),
    }
}

/// Prova chiesta con il parametro di avvio `prova=<nome>`.
fn requested_test<'a>(info: &BootInfo<'a>) -> Option<&'a str> {
    match info.command_line() {
        Ok(text) => text
            .split_ascii_whitespace()
            .find_map(|option| option.strip_prefix("prova=")),
        Err(error) => {
            println!("Parametri di avvio ignorati: {error:?}");
            None
        }
    }
}

/// Le prove girano solo in QEMU e lo chiudono al termine.
fn run_test(name: &str) -> ! {
    panic::exit_emulator_on_panic();
    match name {
        "avvio" => {}
        "panic" => panic!("panic richiesto dalla prova"),
        _ => panic!("prova sconosciuta: {name}"),
    }
    println!("NOVA OS: prova completata");
    nova_hal::exit_emulator(Outcome::Success)
}

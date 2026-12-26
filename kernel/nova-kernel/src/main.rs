//! Kernel di NOVA OS.
//!
//! Oggi installa la gestione delle eccezioni, riceve i dati di avvio, li controlla, ne scrive un
//! riepilogo sulla seriale, prende il controllo di memoria, interrupt e timer e resta in attesa.
//! Non gestisce ancora processi o dispositivi.

#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod console;
mod acpi;
mod boot_data;
mod deferred;
mod entry;
mod heap;
mod limine;
mod memory;
mod panic;
mod processors;
mod tests;
mod time;

use nova_hal::Exception;

/// Primo codice Rust eseguito, chiamato da [`entry`] sullo stack del kernel.
fn kernel_main() -> ! {
    console::init();
    // Il loader può aver lasciato una riga a metà.
    println!("");
    // tools/nova-dev cerca le righe scritte dal kernel: vanno cambiate insieme.
    println!("NOVA OS {}: kernel avviato", env!("CARGO_PKG_VERSION"));

    // Prima di leggere i dati del loader, così un puntatore errato viene segnalato.
    nova_hal::init(on_exception);
    println!("Processore: {}", nova_hal::cpu_info());

    let raw = match limine::boot_info() {
        Ok(raw) => raw,
        Err(error) => panic!("loader non compatibile: {error:?}"),
    };
    let info = match raw.validate() {
        Ok(info) => info,
        Err(error) => panic!("dati di avvio non validi: {error:?}"),
    };
    boot_data::print_summary(&info);
    memory::init(&info);
    let tables = acpi::read_tables(&info);
    time::init(&tables);
    processors::start(&info, &tables);

    if let Some(name) = tests::requested(&info) {
        tests::run(name, &info);
    }
    println!("Nessun'altra attività: il kernel resta in attesa.");
    deferred::run_forever()
}

fn on_exception(exception: &Exception) {
    if exception.is_breakpoint() {
        println!("Eccezione: {exception}");
        return;
    }
    match entry::linked_address(exception.instruction()) {
        Some(address) => panic!("{exception}\n  istruzione nel file del kernel: {address:#x}"),
        None => panic!("{exception}\n  istruzione fuori dal kernel"),
    }
}

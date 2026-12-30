//! Kernel di NOVA OS.
//!
//! Oggi installa la gestione delle eccezioni, riceve i dati di avvio, li controlla, ne scrive un
//! riepilogo sulla seriale, mostra il logo, prende il controllo di memoria, interrupt, timer e
//! processori ed esegue thread propri. Poi avvia il programma iniziale e gli affida i dispositivi: tutto
//! il resto del sistema è fatto di programmi isolati.

#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod console;
mod acpi;
mod boot_data;
mod boot_screen;
mod channel;
mod deferred;
mod device;
mod entropy;
mod entry;
mod heap;
mod isolation;
mod limine;
mod memory;
mod messages;
mod object;
mod panic;
mod pipe;
mod power;
mod process;
mod processors;
mod queue;
mod suspend;
mod sync;
mod system;
mod tests;
mod threads;
mod time;
mod wait;

use alloc::boxed::Box;

use nova_abi::Outcome;
use nova_boot_protocol::RawBootInfo;
use nova_hal::Exception;
use nova_scheduler::{Affinity, Class};

/// Primo codice Rust eseguito, chiamato da [`entry`] sullo stack del kernel.
fn kernel_main(info: *const RawBootInfo) -> ! {
    console::init();
    // Il loader può aver lasciato una riga a metà.
    println!("");
    // tools/nova-dev cerca le righe scritte dal kernel: vanno cambiate insieme.
    println!("NOVA OS {}: kernel avviato", env!("CARGO_PKG_VERSION"));

    // Prima di leggere i dati del loader, così un puntatore errato viene segnalato.
    nova_hal::init(on_exception);
    println!("Processore: {}", nova_hal::cpu_info());

    // SAFETY: il puntatore è nullo oppure indica la struttura preparata dal caricatore di NOVA OS, in memoria che
    // nessuno modifica fino a `memory::init`. I valori si controllano sotto.
    let raw = match unsafe { info.as_ref() } {
        Some(info) => *info,
        None => match limine::boot_info() {
            Ok(raw) => raw,
            Err(error) => panic!("loader non compatibile: {error:?}"),
        },
    };
    boot_screen::use_loader_map(&raw);
    let info = match raw.validate() {
        Ok(info) => info,
        Err(error) => panic!("dati di avvio non validi: {error:?}"),
    };
    boot_data::print_summary(&info);
    memory::init(&info);
    boot_screen::show(&info);
    let tables = acpi::read_tables(&info);
    power::init(&tables);
    memory::defend();
    if let Some(nodes) = &tables.nodes {
        memory::set_nodes(nodes);
    }
    time::init(&tables, info.date());
    messages::init(&tables);
    let page = tables.sleep.and_then(|_| memory::low_page(&info));
    suspend::init(tables.sleep, page);
    let place = processors::start(&info, &tables);
    memory::separate_programs();

    process::init();
    threads::init();
    deferred::init();
    boot_screen::watch();
    device::init(tables.pci, info.framebuffer().ok().flatten());
    // Dopo aver spento l'accesso alla memoria dei dispositivi.
    isolation::init(tables.isolation, &info);
    device::init_slots();
    let raw = Box::new(raw);
    let main = threads::spawn(Class::Interactive, Affinity::ANY, move || {
        first_thread(&raw)
    });
    if let Err(error) = main {
        panic!("primo thread non avviato: {error:?}");
    }
    let _ = nova_hal::disable_interrupts();
    threads::run_processor(place)
}

/// Continua l'avvio in un thread, che a differenza del codice iniziale può attendere.
fn first_thread(raw: &RawBootInfo) {
    // Già accettati da `kernel_main`.
    let Ok(info) = raw.validate() else {
        return;
    };
    if let Some(missing) = nova_hal::MISSING {
        println!(
            "Avvio incompleto su {}: mancano {missing}",
            nova_hal::ARCHITECTURE
        );
    }
    // Le prove che non usano le parti mancanti si eseguono comunque.
    if let Some(name) = tests::requested(&info) {
        tests::run(name, &info);
    }
    if nova_hal::MISSING.is_some() {
        println!("Il kernel resta in attesa, senza programmi.");
        return;
    }
    let Some(system) = system::start(&info) else {
        println!("Programma iniziale assente: il kernel resta in attesa.");
        return;
    };
    match system::wait(&system) {
        Outcome::Exited(0) => power::off(),
        Outcome::Exited(nova_supervision::system::RESTART_CODE) => power::restart(),
        outcome => panic!("programma iniziale interrotto: {outcome:?}"),
    }
}

fn on_exception(exception: &Exception) {
    if exception.is_from_user() {
        process::on_exception(exception);
        return;
    }
    if exception.is_breakpoint() {
        println!("Eccezione: {exception}");
        return;
    }
    match entry::linked_address(exception.instruction()) {
        Some(address) => panic!("{exception}\n  istruzione nel file del kernel: {address:#x}"),
        None => panic!("{exception}\n  istruzione fuori dal kernel"),
    }
}

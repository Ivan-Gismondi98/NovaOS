//! Prove da eseguire in QEMU, scelte con il parametro di avvio `prova=<nome>`.

use nova_boot_protocol::BootInfo;
use nova_hal::{Fault, Outcome};

use crate::{boot_data, panic};

/// Contenuto del modulo che tools/nova-dev aggiunge all'immagine nella prova `dati`.
const TEST_MODULE: &[u8] = b"modulo di prova di NOVA OS\n";

pub(crate) fn requested<'a>(info: &BootInfo<'a>) -> Option<&'a str> {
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

/// Esegue la prova e chiude QEMU con il suo esito.
pub(crate) fn run(name: &str, info: &BootInfo<'_>) -> ! {
    panic::exit_emulator_on_panic();
    match name {
        "avvio" => {}
        "dati" => check_module(info),
        "panic" => panic!("panic richiesto dalla prova"),
        "interruzione" => nova_hal::provoke(Fault::Breakpoint),
        "divisione" => expect_exception(Fault::DivideByZero),
        "istruzione" => expect_exception(Fault::InvalidInstruction),
        "indirizzo" => expect_exception(Fault::InvalidAddress),
        "pagina" => expect_exception(Fault::UnmappedMemory),
        "scrittura" => expect_exception(Fault::WriteToCode),
        "esecuzione" => expect_exception(Fault::ExecuteData),
        "stack" => expect_exception(Fault::StackOverflow),
        _ => panic!("prova sconosciuta: {name}"),
    }
    println!("NOVA OS: prova completata");
    nova_hal::exit_emulator(Outcome::Success)
}

fn expect_exception(fault: Fault) {
    nova_hal::provoke(fault);
    panic!("il processore non ha segnalato l'errore: {fault:?}");
}

fn check_module(info: &BootInfo<'_>) {
    let mut modules = match info.modules() {
        Ok(modules) => modules,
        Err(error) => panic!("moduli non validi: {error:?}"),
    };
    let Some(module) = modules.find(|module| module.name == "prova") else {
        panic!("modulo di prova assente");
    };
    assert!(
        boot_data::read(info, module.range) == TEST_MODULE,
        "contenuto del modulo diverso da quello atteso"
    );
}

//! Programma UEFI di prova di NOVA OS.
//!
//! Dimostra che il firmware trova ed esegue codice NOVA. Non è il kernel e non è un bootloader:
//! scrive sulla console del firmware e spegne la macchina.

#![no_main]
#![no_std]

use uefi::prelude::*;
use uefi::println;
use uefi::runtime::{self, ResetType};

#[entry]
fn main() -> Status {
    // `cargo nova run` cerca la prima e l'ultima riga: vanno cambiate insieme a tools/nova-dev.
    // Niente lettere accentate: la console del firmware può non mostrarle.
    println!("NOVA OS {}", env!("CARGO_PKG_VERSION"));
    println!("Programma UEFI di prova, nessun kernel presente");
    println!("NOVA OS: prova di avvio completata");

    runtime::reset(ResetType::SHUTDOWN, Status::SUCCESS, None);
    // Ci si arriva solo se il firmware non sa spegnere la macchina.
    Status::UNSUPPORTED
}

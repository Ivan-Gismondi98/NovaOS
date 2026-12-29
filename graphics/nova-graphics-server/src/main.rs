//! Servizio grafico: riceve le finestre dei programmi, le compone e le mostra sugli schermi.
//!
//! È l'unico a usare i driver degli schermi, delle tastiere, dei mouse e del tocco. Ogni programma ha un canale proprio e vi si collega con
//! `nova-display-client`: se termina o sbaglia una richiesta perde le sue finestre, gli altri non se ne
//! accorgono. Le regole delle finestre sono in `nova-window-manager`,
//! il significato di tasti e gesti in `nova-input-manager`, il disegno in `nova-compositor`.
#![cfg_attr(target_os = "nova", no_std, no_main)]

#[cfg(target_os = "nova")]
extern crate alloc;

#[cfg(target_os = "nova")]
macro_rules! log {
    ($($argument:tt)*) => {
        // Il registro serve a capire che cosa è successo: un errore non deve fermare il servizio.
        let _ = nova_rt::log_format(format_args!($($argument)*));
    };
}

#[cfg(target_os = "nova")]
mod gestures;
#[cfg(target_os = "nova")]
mod host;
#[cfg(target_os = "nova")]
mod inputs;
#[cfg(target_os = "nova")]
mod programs;
#[cfg(target_os = "nova")]
mod reader;
#[cfg(target_os = "nova")]
mod screens;
#[cfg(target_os = "nova")]
mod server;
#[cfg(target_os = "nova")]
mod start;

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

//! Programma avviato come sessione al posto di quello del sistema. Apre finestre con altri programmi, che
//! sono questo stesso file con un argomento diverso, mentre `tools/nova-dev` guarda lo schermo.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod application;
#[cfg(target_os = "nova")]
mod session;

#[cfg(target_os = "nova")]
fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        None => session::run(),
        Some(role) => application::run(role),
    }
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

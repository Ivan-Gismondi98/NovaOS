//! Prova della scrivania con la vera sessione e il vero gestore delle applicazioni.
//!
//! Lo stesso programma fa da accesso, da scrivania e da applicazione. La scrivania è quella del sistema, con il
//! disegno uguale su ogni processore e un guasto a comando. `tools/nova-dev`, `desktop.rs`, la usa come una persona e
//! confronta lo schermo con le immagini di `examples/scrivania/`. Vanno cambiati insieme.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod program;

#[cfg(target_os = "nova")]
fn main() {
    let path = std::env::args().next().unwrap_or_default();
    match path.rsplit('/').next() {
        Some("accesso") => program::log_in(),
        Some("scrivania") => std::process::exit(program::show_desktop() as i32),
        Some("programma") => program::run_application(),
        _ => panic!("ruolo sconosciuto: {path}"),
    }
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

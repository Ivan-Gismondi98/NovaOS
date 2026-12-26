//! Prova di accessi, sessioni e amministrazione. Prende il posto del programma di accesso e della
//! sessione: ciò che ha già fatto lo ricava da account e password.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod checks;

#[cfg(target_os = "nova")]
fn main() {
    match std::env::args().next().as_deref() {
        Some("accesso") => checks::log_in(),
        Some("sessione") => checks::use_session(),
        other => panic!("ruolo sconosciuto: {other:?}"),
    }
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

//! Prova delle preferenze comuni. Prende il posto del programma di accesso e della sessione: due finestre fatte di
//! componenti seguono le scelte di chi usa il computer. A che punto è lo ricava da account e password.
//!
//! `tools/nova-dev`, `preferences.rs`, confronta lo schermo dopo ogni messaggio e riavvia il computer. Vanno cambiati
//! insieme.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod program;

#[cfg(target_os = "nova")]
fn main() {
    match std::env::args().next().as_deref() {
        Some("accesso") => program::log_in(),
        Some("sessione") => program::use_session(),
        other => panic!("ruolo sconosciuto: {other:?}"),
    }
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

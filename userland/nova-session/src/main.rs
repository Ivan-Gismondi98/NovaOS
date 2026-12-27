//! Sessione di un utente: avvia la scrivania e, per suo conto, le applicazioni.
//!
//! Finché la scrivania non è sul disco saluta l'utente, prova la sua cartella e termina.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod session;

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Il programma iniziale capisce così se l'utente vuole anche riavviare o spegnere.
    std::process::exit(session::run()?)
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

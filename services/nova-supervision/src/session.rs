//! Ciò che la sessione di un utente e il programma iniziale devono sapere l'uno dell'altra.
//!
//! I codici con cui finisce, e prima di lei la sua scrivania, li legge soltanto chi l'ha avviata: un'applicazione non
//! può così riavviare o spegnere il computer.

/// Nome dell'handle con cui la sessione sa quante risorse del computer sono in uso. Non è un canale.
pub const MACHINE: &str = "computer";

/// L'utente è uscito.
pub const LOG_OUT_CODE: u32 = 0;
/// L'utente vuole riavviare il computer.
pub const RESTART_CODE: u32 = 10;
/// L'utente vuole spegnere il computer.
pub const SHUT_DOWN_CODE: u32 = 11;

/// L'ha voluto l'utente: non è un'interruzione.
#[must_use]
pub fn is_deliberate(code: u32) -> bool {
    matches!(code, LOG_OUT_CODE | RESTART_CODE | SHUT_DOWN_CODE)
}

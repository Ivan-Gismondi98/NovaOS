//! Codici con cui finisce la sessione di un utente, e prima di lei la sua scrivania.
//!
//! Li legge soltanto chi l'ha avviata: un'applicazione non può così riavviare o spegnere il computer.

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

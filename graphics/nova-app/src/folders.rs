//! Cartelle che un'applicazione vede. Tutto il resto del disco non esiste, per lei.

/// Cartella soltanto dell'applicazione, diversa per ogni utente. Qui si conserva ciò che deve restare.
pub const DATA: &str = "/dati";
/// I file del pacchetto, in sola lettura.
pub const APPLICATION: &str = "/applicazione";
/// Documenti dell'utente. C'è solo con il permesso `documenti`, e si può modificare solo con `modifica-documenti`.
///
/// Per un file alla volta non serve alcun permesso: vedere [`files`](crate::files).
pub const DOCUMENTS: &str = "/documenti";

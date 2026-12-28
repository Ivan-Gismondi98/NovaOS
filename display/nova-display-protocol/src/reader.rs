//! Canale verso il lettore dello schermo. Il servizio grafico gli invia solo ciò che va detto, mai immagini o finestre.

/// Il lettore si dichiara al gestore dei servizi con questo nome.
pub const SERVICE: &str = "lettore";
/// I 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4c45_0001;
/// Smette ciò che sta dicendo e dice un testo UTF-8, lungo al massimo [`crate::Speech::MAX_LENGTH`]. La risposta arriva
/// subito, non alla fine.
pub const SAY: u32 = 1;
/// Smette ciò che sta dicendo.
pub const STOP: u32 = 2;

/// Tipi delle risposte.
pub mod reply {
    pub const DONE: u32 = 100;
    /// La richiesta non rispetta il protocollo.
    pub const REFUSED: u32 = 101;
    /// La voce non si può usare, per esempio perché manca un'uscita audio.
    pub const SILENT: u32 = 102;
}

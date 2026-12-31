//! Ciò che l'ambiente di recupero consegna al programma che parla con l'utente, l'assistente.

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5245_0001;

/// Supporto con il sistema da installare, in sola lettura. Manca se nessun disco ne contiene uno. Handle: un
/// canale verso la partizione.
pub const MEDIUM: u32 = 1;
/// Disco che si può installare o riparare, intero. Handle: un canale verso il disco.
pub const DISK: u32 = 2;
/// Non c'è altro.
pub const START: u32 = 3;
/// Richiesta dell'assistente: i dischi USB su cui l'utente può copiare i documenti. **Prima vanno chiusi quelli ricevuti
/// con la richiesta precedente**, altrimenti mancano.
pub const FIND: u32 = 4;
/// Disco USB, intero. Handle: un canale verso il disco. Non è mai il supporto.
pub const EXTERNAL: u32 = 5;
/// Fine della risposta a [`FIND`].
pub const FOUND: u32 = 6;

/// Il computer è partito senza firmware UEFI: il disco va reso avviabile allo stesso modo. Arriva prima di [`START`].
pub const WITHOUT_UEFI: u32 = 7;

/// Nome del modulo che contiene l'assistente.
pub const MODULE: &str = "assistente";
/// Nome del modulo con il servizio grafico. Se c'è, l'assistente è un programma con la libreria standard: riceve il canale
/// di questo protocollo come servizio [`MODULE`], e un ingresso allo schermo.
pub const GRAPHICS: &str = "grafica";
/// Nomi dei moduli con la voce e con il servizio audio. Se ci sono, il lettore dello schermo si accende con la stessa
/// scorciatoia del sistema installato. La voce usa la libreria standard e contiene i dati della sua lingua.
pub const READER: &str = "lettore";
pub const AUDIO: &str = "audio";
/// Codice con cui l'assistente chiede di riavviare il computer; con zero lo si può spegnere.
pub const RESTART_CODE: u32 = super::system::RESTART_CODE;

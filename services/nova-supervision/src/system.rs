//! Ciò che il programma iniziale riceve: dal kernel, tramite il primo canale, e dal programma che
//! chiede nome e password.

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5359_0001;

/// Parametri di avvio. Dati: testo, vuoto se il kernel non ha potuto leggerli.
pub const OPTIONS: u32 = 1;
/// Programma caricato insieme al kernel. Dati: nome. Handle: il programma.
pub const PROGRAM: u32 = 2;
/// Dispositivo trovato dal kernel. Handle: il dispositivo.
pub const DEVICE: u32 = 3;
/// Non c'è altro. Dati: pagine a disposizione del programma, su 8 byte.
pub const START: u32 = 4;

/// Byte dei parametri di avvio; oltre questa lunghezza il kernel non li consegna.
pub const MAX_OPTIONS: usize = 1024;
/// Nome del modulo che contiene il programma iniziale.
pub const MODULE: &str = "sistema";

/// Apre la sessione di un accesso riuscito. Dati: il biglietto del servizio di identità. Lo invia il
/// programma di accesso, sul canale con nome [`SERVICE`], prima di terminare. Se termina senza, il
/// sistema si chiude.
pub const OPEN_SESSION: u32 = 10;
/// Nome del canale verso il programma iniziale.
pub const SERVICE: &str = "sistema";

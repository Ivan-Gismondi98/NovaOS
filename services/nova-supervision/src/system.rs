//! Ciò che il kernel consegna al programma iniziale, tramite il suo primo canale.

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

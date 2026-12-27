//! Protocollo con cui una sessione usa i dischi esterni, come le chiavette.
//!
//! Mostra soltanto quelli, e solo in lettura. Il servizio è [`SERVICE`].

pub const SERVICE: &str = "dischi-esterni";
/// I 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4544_0001;

/// Chiede di sapere quando un disco viene collegato o tolto. Risposta: [`WATCHING`]. Vale solo l'ultima richiesta
/// di ogni canale.
pub const WATCH: u32 = 1;
/// Chiede un volume. Dati: posizione nell'elenco, su 4 byte. Risposta: [`VOLUME`] o [`END`].
pub const LIST: u32 = 2;
/// Chiede la cartella principale di un volume. Dati: identificatore. Risposta: [`OPENED`] o [`REFUSED`].
pub const OPEN: u32 = 3;

/// Handle: un evento, segnalato a ogni cambiamento.
pub const WATCHING: u32 = 1;
/// Dati: [`crate::Volume`].
pub const VOLUME: u32 = 2;
pub const END: u32 = 3;
/// Handle: un canale verso la cartella. Si chiude se il filesystem non si può usare, o quando il disco viene tolto.
pub const OPENED: u32 = 4;
/// Dati: [`crate::Refusal`] su un byte.
pub const REFUSED: u32 = 5;

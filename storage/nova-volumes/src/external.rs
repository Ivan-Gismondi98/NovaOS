//! Protocollo con cui una sessione usa i dischi esterni, come le chiavette.
//!
//! Mostra soltanto quelli. Un volume si apre in sola lettura, tranne che con [`CHANGE`]. Il servizio è [`SERVICE`].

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

/// Come [`OPEN`], ma la cartella si può modificare. Solo per i volumi ext4, e non mentre qualcuno usa il volume in sola
/// lettura.
pub const CHANGE: u32 = 4;
/// Smette di usare un volume, per tutti, dopo averne reso permanenti le modifiche. Dati: identificatore. Risposta:
/// [`CLOSING`] o [`REFUSED`]. Quando ha finito lo stato del volume cambia, e l'evento di [`WATCH`] viene segnalato.
pub const CLOSE: u32 = 5;
/// Chiede un altro canale con gli stessi diritti, da consegnare a un programma fidato. Risposta: [`OPENED`] o
/// [`REFUSED`].
pub const SHARE: u32 = 6;

/// Handle: un evento, segnalato a ogni cambiamento.
pub const WATCHING: u32 = 1;
/// Dati: [`crate::Volume`].
pub const VOLUME: u32 = 2;
pub const END: u32 = 3;
/// Handle: un canale verso la cartella. Si chiude se il filesystem non si può usare, o quando il disco viene tolto.
pub const OPENED: u32 = 4;
pub const CLOSING: u32 = 6;
/// Dati: [`crate::Refusal`] su un byte.
pub const REFUSED: u32 = 5;

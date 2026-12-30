//! Comandi e lavori USB eseguiti al posto di un controller xHCI.
//!
//! I controller più vecchi trasmettono solo ciò che trovano nei propri elenchi. [`Engine`] riceve gli stessi lavori e
//! comandi di uno xHCI, dalle stesse code, li mette in quegli elenchi e ne restituisce gli stessi avvisi: chi lo usa non
//! deve distinguerli. Ciò che uno xHCI fa da sé, come assegnare gli indirizzi, lo fa l'esecutore, che va chiamato spesso
//! perché questi controller di rado possono avvisare. Il crate non dipende dal sistema e non attende mai.
//!
//! Registri ed elenchi sono di ogni tipo di controller, che li offre con [`Host`] e [`Queue`].

#![no_std]

mod channel;
mod engine;

use nova_registers::Registers;
use nova_usb::Transfer;
use nova_xhci::{Outcome, Port, Speed};

pub use channel::Channel;
pub use engine::{Area, Engine, MAX_CHANNELS, MAX_EVENTS, memory_length};

/// Parti in cui si divide un lavoro, al massimo.
pub const MAX_PARTS: usize = 17;

/// Spazio per gli elenchi del controller. Dopo ci sono i lavori con cui l'esecutore assegna un indirizzo.
pub const LISTS: usize = 2 * nova_xhci::PAGE - 1024;

/// Registri ed elenchi di un tipo di controller.
pub trait Host {
    type Queue: Queue + 'static;

    /// Byte degli elenchi, che stanno all'inizio della memoria dell'esecutore: al massimo [`LISTS`].
    const LISTS: usize;

    /// Porte, numerate da 1.
    fn ports(&self) -> u8;
    fn port(&self, port: u8) -> Port;
    /// La porta ha qualcosa da segnalare, finché chi la usa non lo conferma.
    fn has_news(&self, port: u8) -> bool;
    /// Il ripristino della porta è durato abbastanza.
    fn finish_port_reset(&self, port: u8);
    /// Il ripristino della porta è concluso.
    fn port_was_reset(&self, _port: u8) {}

    /// Aggiunge una coda appena creata. `interval` è l'esponente di 2 in unità di 125 microsecondi.
    fn insert(&self, queue: &Self::Queue, transfer: Transfer, interval: u32);
    /// Ferma una coda prima di toglierla. Vero se il controller se ne accorge solo dal millisecondo successivo.
    fn stop(&self, _queue: &Self::Queue) -> bool {
        false
    }
    /// Toglie la coda in questa posizione. Il controller può usarla ancora per poco.
    fn remove(&self, channels: &[Option<Channel<Self::Queue>>], index: usize);
    /// Chiede di dimenticare le code tolte.
    fn release(&self);
    fn is_released(&self) -> bool;
    /// L'esecutore ha visto che le code tolte sono libere.
    fn acknowledge_release(&self);
    /// Ci sono nuovi lavori in una coda di questo tipo.
    fn notify(&self, transfer: Transfer);
}

/// Dispositivo a cui appartiene un canale.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    /// Indirizzo nel bus.
    pub address: u8,
    pub speed: Speed,
    /// Indirizzo e porta del concentratore veloce che traduce.
    pub translator: (u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Richiesta di controllo.
    Setup,
    Out,
    In,
}

/// Alternanza dei pacchetti.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    First,
    Second,
    /// Quella che segue i lavori precedenti della coda.
    Next,
}

/// Trasferimento da eseguire, che è una parte di un lavoro.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    /// Tutti i byte sono sotto i 4 GiB.
    pub address: u32,
    pub length: u32,
    pub kind: Kind,
    pub toggle: Toggle,
}

impl Part {
    const EMPTY: Self = Self {
        address: 0,
        length: 0,
        kind: Kind::Out,
        toggle: Toggle::Next,
    };
}

/// Esito delle parti affidate a una coda.
#[derive(Clone, Copy, Debug)]
pub struct Report {
    /// Byte non trasferiti di ogni parte.
    pub left: [u32; MAX_PARTS],
    /// Parte non riuscita, e perché. Quelle dopo non sono partite.
    pub failure: Option<(usize, Outcome)>,
}

/// Coda di un canale nella memoria letta dal controller.
pub trait Queue: Sized {
    /// Byte della memoria di una coda. Divide una pagina.
    const LENGTH: usize;
    /// Byte di una parte, al massimo.
    const PART: u32;
    /// Parti di un lavoro, al massimo [`MAX_PARTS`].
    const PARTS: usize;

    /// Prepara una coda ferma. `memory` è lunga [`Self::LENGTH`]; `place` è il posto tra i canali del dispositivo;
    /// `order` distribuisce i canali periodici.
    fn new(
        memory: (Registers, u32),
        place: u8,
        channel: &nova_xhci::Channel,
        target: &Target,
        order: usize,
    ) -> Self;

    /// Cambia il dispositivo e la dimensione dei pacchetti, mentre non ci sono lavori in corso.
    fn describe(&self, target: &Target, packet: u16);

    /// Fa partire queste parti, con la precedente già conclusa.
    fn submit(&self, parts: &[Part]);

    /// Esito delle ultime `count` parti, se sono finite. Dopo, nessuna resta attiva.
    fn poll(&self, count: usize) -> Option<Report>;

    /// Riprende dopo un errore: anche il dispositivo ricomincia l'alternanza dei pacchetti.
    fn restart(&self);
}

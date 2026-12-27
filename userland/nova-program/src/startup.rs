//! Dati che un programma riceve da chi lo avvia.
//!
//! Il primo handle del programma è un canale su cui arrivano argomenti, variabili, cartelle, servizi e
//! flussi, un messaggio per ciascuno, fino a [`Kind::End`]. Un programma ha soltanto ciò che trova qui: senza
//! cartelle non raggiunge alcun file.

use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};

/// Stack del thread principale di un programma con la libreria standard. Quello predefinito, da 64 KiB, non basta a
/// disegnare una finestra.
pub const STACK_PAGES: u32 = 64;

/// Primo argomento di un servizio dichiarato sul disco. Il suo canale è quello del gestore dei servizi, non quello con i
/// dati di questo modulo.
pub const SERVICE: u64 = 1;
/// Nome con cui un servizio che usa la libreria standard trova il canale del suo gestore.
pub const MANAGER: &str = "gestore";

/// Protocollo; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5354_0001;
/// Byte di ogni messaggio. I dati più lunghi si dividono in più messaggi.
pub const MAX_LENGTH: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    /// Inizio dei dati del messaggio successivo.
    Part = 1,
    /// Argomento. Il primo è il nome del programma.
    Argument = 2,
    /// Variabile d'ambiente, nella forma `nome=valore`.
    Variable = 3,
    /// Cartella accessibile. Dati: percorso assoluto in cui il programma la vede. Handle: canale del
    /// servizio dei file.
    Folder = 4,
    /// Cartella corrente. Dati: percorso assoluto.
    Directory = 5,
    /// Handle: capo di un flusso da cui leggere.
    Input = 6,
    /// Handle: capo di un flusso in cui scrivere.
    Output = 7,
    /// Come [`Self::Output`], per gli errori.
    Error = 8,
    /// Fine dei dati: il canale non serve più.
    End = 9,
    /// Canale verso un servizio. Dati: nome con cui il programma lo cerca. Handle: il canale.
    Service = 10,
    /// File già aperto, che un livello di compatibilità passa a un altro processo dello stesso tipo. Il
    /// formato dei dati è suo; gli altri programmi lo ignorano. Handle: solo per i flussi.
    File = 11,
    /// Stato di un programma già in esecuzione, che un livello di compatibilità passa a un processo con una
    /// copia della sua memoria. Il formato è suo; gli altri programmi lo ignorano.
    State = 12,
    /// Handle con cui due processi di un livello di compatibilità si avvisano. Gli altri programmi lo ignorano.
    Signals = 13,
}

impl Kind {
    const ALL: [Self; 13] = [
        Self::Part,
        Self::Argument,
        Self::Variable,
        Self::Folder,
        Self::Directory,
        Self::Input,
        Self::Output,
        Self::Error,
        Self::End,
        Self::Service,
        Self::File,
        Self::State,
        Self::Signals,
    ];
}

/// Invia un dato. `timeout` vale per ogni messaggio: il programma potrebbe non leggerli mai.
pub fn send(
    channel: &Channel,
    kind: Kind,
    mut data: &[u8],
    handle: Option<Handle>,
    timeout: Option<Duration>,
) -> Result<(), CallError> {
    while let Some((part, rest)) = data.split_at_checked(MAX_LENGTH)
        && !rest.is_empty()
    {
        let mut message = Message {
            protocol: PROTOCOL,
            kind: Kind::Part as u32,
            data: part,
            ..Message::default()
        };
        channel.send(&mut message, timeout)?;
        data = rest;
    }
    let mut message = Message {
        protocol: PROTOCOL,
        kind: kind as u32,
        data,
        handles: [handle, None, None, None],
    };
    channel.send(&mut message, timeout)
}

/// Riceve un messaggio. Restituisce tipo, lunghezza dei dati e handle, o `None` se non segue il
/// protocollo.
pub fn receive(
    channel: &Channel,
    buffer: &mut [u8; MAX_LENGTH],
) -> Option<(Kind, usize, Option<Handle>)> {
    let received = channel.receive(buffer, None).ok()?;
    if received.protocol != PROTOCOL {
        return None;
    }
    let kind = Kind::ALL
        .into_iter()
        .find(|kind| *kind as u32 == received.kind)?;
    let [handle, ..] = received.handles;
    Some((kind, received.length, handle))
}

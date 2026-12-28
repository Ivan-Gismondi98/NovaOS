//! Ingresso con cui una sessione ritrova i servizi che si sono interrotti.
//!
//! All'inizio la sessione riceve un canale verso ogni servizio. Se un servizio si interrompe il canale si chiude: da qui
//! la sessione ne chiede un altro al programma iniziale, che decide se può averlo.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message};

/// Nome con cui la sessione riceve l'ingresso.
pub const SERVICE: &str = "servizi";
/// Lunghezza massima del nome di un servizio.
const MAX_NAME: usize = 32;
const PROTOCOL: u32 = u32::from_le_bytes(*b"SESS");
const OPEN: u32 = 1;
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Il programma iniziale attende che il servizio riparta, o rinuncia prima.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));

/// L'ingresso non serve più.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lost;

#[derive(Debug)]
pub struct Door(pub Channel);

impl Door {
    /// Chiede un altro canale verso un servizio, con gli stessi diritti del primo. Assente se il servizio non funziona, o
    /// se la sessione non può usarlo.
    ///
    /// Dopo un errore l'ingresso va lasciato: una risposta in ritardo potrebbe riguardare un altro servizio.
    pub fn open(&self, name: &str) -> Result<Option<Channel>, Lost> {
        let mut message = Message {
            protocol: PROTOCOL,
            kind: OPEN,
            data: name.as_bytes(),
            ..Message::default()
        };
        let received = self
            .0
            .send(&mut message, TIMEOUT)
            .and_then(|()| self.0.receive(&mut [], TIMEOUT))
            .map_err(|_| Lost)?;
        if (received.protocol, received.kind) != (PROTOCOL, OPEN) {
            return Err(Lost);
        }
        let [channel, ..] = received.handles;
        Ok(channel.map(Channel))
    }
}

/// Risponde a una richiesta di [`Door::open`] già arrivata, con ciò che restituisce `open`. Falso se l'ingresso non serve
/// più: la sessione lo ha chiuso o non segue il protocollo.
pub fn answer_door(door: &Channel, open: impl FnOnce(&str) -> Option<Channel>) -> bool {
    let mut name = [0; MAX_NAME];
    let received = match door.receive(&mut name, NOW) {
        Err(CallError::TimedOut) => return true,
        Ok(received) if (received.protocol, received.kind) == (PROTOCOL, OPEN) => received,
        _ => return false,
    };
    let Ok(name) = str::from_utf8(&name[..received.length]) else {
        return false;
    };
    let mut message = Message {
        protocol: PROTOCOL,
        kind: OPEN,
        data: &[],
        handles: [open(name).map(|channel| channel.0), None, None, None],
    };
    door.send(&mut message, NOW).is_ok()
}

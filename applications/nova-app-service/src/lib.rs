//! Servizi che un pacchetto offre alle applicazioni che lo richiedono.
//!
//! Un servizio è un programma senza finestra. Lo avvia il gestore delle applicazioni insieme alla prima che lo richiede
//! nel proprio manifesto, e gli consegna un canale, [`SERVICE`], da cui arriva un altro canale per ognuna, con il suo
//! identificativo: lo garantisce il gestore, non chi chiede. L'applicazione riceve l'altro capo, con il nome dato da
//! [`service_name`].
//!
//! Su quel canale passano domande e risposte, byte di cui questo modulo non conosce il significato. Quelle lunghe si
//! dividono in più messaggi. **Protocollo provvisorio.**

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod parts;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::{CallError, now};

use parts::{Assembly, split};

/// Nome con cui un servizio riceve il canale da cui arrivano le applicazioni.
pub const SERVICE: &str = "applicazioni-collegate";
/// Byte di una domanda o di una risposta.
pub const MAX_LENGTH: usize = 64 << 10;
/// Applicazioni collegate insieme: il gestore ne avvia meno.
pub const MAX_CLIENTS: usize = 32;

const PROTOCOL: u32 = 0x4153_0001;
/// Un'applicazione si collega. Il messaggio contiene il suo identificativo e il canale.
const CLIENT: u32 = 1;
/// Byte di un identificativo.
const MAX_NAME: usize = 32;
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Chi ha fatto una domanda ne legge la risposta. Se non lo fa, dopo questo tempo perde il servizio: gli altri aspettano.
const READING: Option<Duration> = Some(Duration::from_secs(1));

/// Nome con cui un'applicazione riceve il servizio del pacchetto `package`. Nessun servizio del sistema contiene un punto.
#[must_use]
pub fn service_name(package: &str) -> String {
    format!("pacchetto.{package}")
}

/// Presenta a un servizio l'applicazione `name`, a cui va consegnato l'altro capo di `channel`.
pub fn introduce(door: &Channel, name: &str, channel: Channel) -> Result<(), CallError> {
    let mut message = Message {
        protocol: PROTOCOL,
        kind: CLIENT,
        data: name.as_bytes(),
        ..Message::default()
    };
    message.handles[0] = Some(channel.0);
    door.send(&mut message, NOW)
}

/// Un servizio, dalla parte di chi lo usa. Un solo thread alla volta.
#[derive(Debug)]
pub struct Service {
    channel: Channel,
    last: u32,
}

impl Service {
    #[must_use]
    pub fn new(channel: Channel) -> Self {
        Self { channel, last: 0 }
    }

    /// Fa una domanda e attende la risposta. Dopo [`CallError::TimedOut`] se ne può fare un'altra; se la
    /// precedente non era partita tutta, però, il servizio si scollega.
    pub fn ask(&mut self, question: &[u8], limit: Duration) -> Result<Vec<u8>, CallError> {
        let end = now().saturating_add(limit);
        let rest = || Some(end.saturating_sub(now()));
        self.last = self.last.wrapping_add(1);
        send(&self.channel, self.last, question, rest)?;
        let mut assembly = Assembly::default();
        loop {
            // Una risposta in ritardo a una domanda precedente si scarta.
            if let Some((number, answer)) = receive(&self.channel, &mut assembly, rest())?
                && number == self.last
            {
                return Ok(answer);
            }
        }
    }
}

struct Client {
    name: String,
    channel: Channel,
    assembly: Assembly,
}

/// Risponde alle applicazioni, una domanda alla volta, finché il gestore non chiude `door` e l'ultima si scollega. `answer`
/// riceve l'identificativo di chi chiede e la domanda. Una risposta troppo lunga scollega chi l'ha chiesta.
pub fn serve(
    door: Channel,
    mut answer: impl FnMut(&str, &[u8]) -> Vec<u8>,
) -> Result<(), CallError> {
    let mut door = Some(door);
    let mut clients: Vec<Client> = Vec::new();
    while door.is_some() || !clients.is_empty() {
        let mut handles: Vec<&Handle> = clients.iter().map(|client| &client.channel.0).collect();
        // Raggiunto il limite, le altre attendono.
        let open = door.as_ref().filter(|_| clients.len() < MAX_CLIENTS);
        handles.extend(open.map(|door| &door.0));
        let ready = wait(&handles, None)?;
        if let Some(client) = clients.get_mut(ready) {
            let is_open = match receive(&client.channel, &mut client.assembly, NOW) {
                Ok(Some((number, question))) => {
                    let answer = answer(&client.name, &question);
                    send(&client.channel, number, &answer, || READING).is_ok()
                }
                Ok(None) | Err(CallError::TimedOut) => true,
                Err(_) => false,
            };
            if !is_open {
                clients.remove(ready);
            }
        } else if let Some(open) = &door {
            match accept(open) {
                Ok(client) => clients.push(client),
                Err(CallError::TimedOut) => {}
                Err(_) => door = None,
            }
        }
    }
    Ok(())
}

fn accept(door: &Channel) -> Result<Client, CallError> {
    let mut name = [0; MAX_NAME];
    let received = door.receive(&mut name, NOW)?;
    let [channel, ..] = received.handles;
    let name = name
        .get(..received.length)
        .and_then(|name| str::from_utf8(name).ok());
    match (received.protocol, received.kind, name, channel) {
        (PROTOCOL, CLIENT, Some(name), Some(channel)) => Ok(Client {
            name: name.into(),
            channel: Channel(channel),
            assembly: Assembly::default(),
        }),
        _ => Err(CallError::Argument),
    }
}

/// `limit` dice quanto attendere ancora, prima di ogni messaggio.
fn send(
    channel: &Channel,
    number: u32,
    data: &[u8],
    limit: impl Fn() -> Option<Duration>,
) -> Result<(), CallError> {
    if data.len() > MAX_LENGTH {
        return Err(CallError::Argument);
    }
    for (kind, part) in split(number, data) {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &part,
            ..Message::default()
        };
        channel.send(&mut message, limit())?;
    }
    Ok(())
}

/// Legge un messaggio. Restituisce numero e contenuto quando è l'ultimo.
fn receive(
    channel: &Channel,
    assembly: &mut Assembly,
    limit: Option<Duration>,
) -> Result<Option<(u32, Vec<u8>)>, CallError> {
    let mut part = [0; parts::PART];
    let received = channel.receive(&mut part, limit)?;
    let data = part.get(..received.length).unwrap_or_default();
    if received.protocol != PROTOCOL {
        return Err(CallError::Argument);
    }
    assembly
        .add(received.kind, data)
        .map_err(|parts::Malformed| CallError::Argument)
}

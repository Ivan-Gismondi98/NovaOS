//! Ora esatta da un server che dimostra di essere quello scelto: Network Time Security, RFC 8915, sopra NTPv4.
//!
//! Prima ci si accorda sulle chiavi con TLS ([`agree`]), poi un solo messaggio UDP porta l'ora ([`Query`]). Chi si trova
//! sul percorso può impedire la risposta o ritardarla, ma non cambiarla. Qui ci sono solo i messaggi: i calcoli sono di
//! `rustls` e `aes-siv`.

#![forbid(unsafe_code)]

mod agreement;
mod packet;

pub use agreement::{Agreement, KEY_PORT, PROTOCOL, TIME_PORT, agree};
pub use packet::{MAX_PACKET, Query, Sample};

use std::io;

use nova_tls::Refusal;

/// Perché da un server non si è avuta l'ora.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Non risponde, o la connessione si è interrotta.
    Network,
    /// Il certificato non è di questo server, o nessuno di cui ci si fida lo garantisce.
    Certificate,
    /// Il certificato non vale alla data del computer, che di solito è quella sbagliata.
    Date,
    /// La risposta non viene dal server, o qualcuno l'ha cambiata.
    Forged,
    /// Non segue il protocollo, o dice di non conoscere l'ora.
    Server,
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        match Refusal::of(&error) {
            None => Self::Network,
            Some(Refusal::Expired | Refusal::NotYetValid) => Self::Date,
            Some(
                Refusal::OtherName | Refusal::UnknownAuthority | Refusal::Forged | Refusal::Revoked,
            ) => Self::Certificate,
            Some(Refusal::TooOld | Refusal::Protocol) => Self::Server,
        }
    }
}

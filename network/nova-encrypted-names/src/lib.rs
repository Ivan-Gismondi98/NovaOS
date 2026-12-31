//! Traduzione dei nomi con un server cifrato: DNS sopra TLS, RFC 7858 nella forma «strict» della RFC 8310.
//!
//! Il server si indica con indirizzo e nome del certificato, quindi per raggiungerlo non serve tradurre nulla. Se non
//! dimostra di essere quello scelto non riceve nessuna domanda. Qui non c'è un modo di chiedere in chiaro.

#![forbid(unsafe_code)]

mod question;
#[cfg(target_os = "nova")]
pub mod service;

use std::io::{self, Read, Write};
use std::net::IpAddr;

use nova_tls::revocation::Certificate;
use nova_tls::{Client, Refusal, Stream};
pub use question::{Kind, question};

/// Porta TCP del server.
pub const PORT: u16 = 853;
/// Nome del protocollo dentro TLS.
pub const PROTOCOL: &str = "dot";
/// Risposte ad altre domande che si saltano prima di rinunciare.
const MAX_OTHERS: usize = 4;

/// Perché una domanda non ha avuto risposta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Il server non risponde, o la connessione si è interrotta.
    Network,
    /// Il certificato non è di questo server, o nessuno di cui ci si fida lo garantisce.
    Certificate,
    /// Il certificato non vale alla data del computer.
    Date,
    /// Non segue il protocollo.
    Server,
    /// Il nome non si può chiedere.
    Name,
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

/// Connessione con un server che ha dimostrato di essere quello scelto.
pub struct Connection<S: Read + Write>(Stream<S>);

impl<S: Read + Write> Connection<S> {
    /// `name` è il nome del certificato, e `stream` è già collegato alla porta [`PORT`].
    ///
    /// # Errors
    ///
    /// Il server non risponde, o non è `name`. In quel caso non ha ricevuto domande.
    pub fn open(client: &Client, name: &str, stream: S) -> Result<Self, Error> {
        // Un server può non indicare il protocollo: sulla sua porta ce n'è uno solo.
        let stream = client.with_protocols(&[PROTOCOL]).connect(name, stream)?;
        Ok(Self(stream))
    }

    /// Il canale sottostante, per esempio per cambiare l'attesa.
    #[must_use]
    pub fn channel(&self) -> &S {
        self.0.channel()
    }

    /// Il certificato del server, per sapere se è stato revocato.
    #[must_use]
    pub fn certificate(&self) -> Option<Certificate> {
        self.0.certificate()
    }

    /// Chiede gli indirizzi di `name`. Un nome che non ne ha dà un elenco vuoto. `id` distingue le domande.
    ///
    /// # Errors
    ///
    /// Dopo un errore diverso da [`Error::Name`] la connessione non serve più.
    pub fn ask(&mut self, id: u16, name: &str, kind: Kind) -> Result<Vec<IpAddr>, Error> {
        self.exchange(id, name, kind, |answer, question| {
            question::read(answer, question, kind)
        })
    }

    /// Chiede le chiavi con cui un sito fa nascondere il proprio nome, da leggere con `nova_tls::HiddenName`. Nessun byte se
    /// non ne pubblica.
    ///
    /// # Errors
    ///
    /// Come [`Self::ask`].
    pub fn ask_keys(&mut self, id: u16, name: &str) -> Result<Vec<u8>, Error> {
        self.exchange(id, name, Kind::Site, question::read_keys)
    }

    fn exchange<T>(
        &mut self,
        id: u16,
        name: &str,
        kind: Kind,
        read: impl Fn(&[u8], &[u8]) -> Result<Option<T>, Error>,
    ) -> Result<T, Error> {
        let question = question(id, name, kind).ok_or(Error::Name)?;
        // Lunghezza e messaggio insieme, in un solo pacchetto.
        let mut message = (question.len() as u16).to_be_bytes().to_vec();
        message.extend_from_slice(&question);
        self.0.write_all(&message)?;
        self.0.flush()?;
        for _ in 0..MAX_OTHERS {
            let mut length = [0; 2];
            self.0.read_exact(&mut length)?;
            let mut answer = vec![0; usize::from(u16::from_be_bytes(length))];
            self.0.read_exact(&mut answer)?;
            if let Some(found) = read(&answer, &question)? {
                return Ok(found);
            }
        }
        Err(Error::Server)
    }
}

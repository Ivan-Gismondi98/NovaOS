//! Connessione cifrata per chi non può attendere: i dati passano quando il canale è pronto.

use std::io::{self, ErrorKind, Read, Write};
use std::sync::Arc;

use rustls::pki_types::ServerName;
use rustls::{AlertDescription, CertificateError, ClientConnection, Error, PeerIncompatible};

use crate::Client;
use crate::revocation::Certificate;

/// Byte letti dal canale in una volta.
const PART: usize = 16 << 10;
/// Byte da inviare che la sessione conserva, prima che chi scrive debba attendere.
const MAX_WAITING: usize = 64 << 10;

/// Perché una connessione cifrata non si può usare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Il certificato non vale più.
    Expired,
    /// Il certificato non vale ancora: di solito è l'orologio a essere sbagliato.
    NotYetValid,
    /// Il certificato è di un altro sito.
    OtherName,
    /// Nessuno di cui ci si fida garantisce per il certificato.
    UnknownAuthority,
    /// Il certificato è alterato, o chi lo presenta non ne ha la chiave.
    Forged,
    /// Chi garantiva per il certificato ha detto di non fidarsene più.
    Revoked,
    /// Il server non conosce nessuno degli algoritmi sicuri.
    TooOld,
    /// Non segue il protocollo, o i dati sono stati alterati.
    Protocol,
}

impl Refusal {
    /// Il motivo di un errore di questo modulo. `None` se la connessione si è solo interrotta.
    #[must_use]
    pub fn of(error: &io::Error) -> Option<Self> {
        error.get_ref()?.downcast_ref::<Error>().map(Self::from)
    }
}

impl From<&Error> for Refusal {
    fn from(error: &Error) -> Self {
        use CertificateError as Wrong;
        match error {
            Error::InvalidCertificate(wrong) => match wrong {
                Wrong::Expired | Wrong::ExpiredContext { .. } => Self::Expired,
                Wrong::NotValidYet | Wrong::NotValidYetContext { .. } => Self::NotYetValid,
                Wrong::NotValidForName | Wrong::NotValidForNameContext { .. } => Self::OtherName,
                Wrong::UnknownIssuer => Self::UnknownAuthority,
                Wrong::Revoked => Self::Revoked,
                _ => Self::Forged,
            },
            Error::NoCertificatesPresented => Self::UnknownAuthority,
            Error::PeerIncompatible(
                PeerIncompatible::ServerTlsVersionIsDisabledByOurConfig
                | PeerIncompatible::ServerDoesNotSupportTls12Or13,
            )
            | Error::AlertReceived(
                AlertDescription::ProtocolVersion
                | AlertDescription::HandshakeFailure
                | AlertDescription::InsufficientSecurity,
            ) => Self::TooOld,
            _ => Self::Protocol,
        }
    }
}

/// Una connessione cifrata, senza il canale che la trasporta.
pub struct Session {
    connection: ClientConnection,
    name: ServerName<'static>,
    /// Il server ha chiuso il canale.
    is_cut: bool,
}

fn wrong(error: Error) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, error)
}

/// Il risultato, oppure `None` se bisogna attendere.
fn now<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(None),
        Err(error) => Err(error),
    }
}

impl Client {
    /// Prepara una connessione verso `name`, un nome o un indirizzo. Nulla è ancora partito.
    ///
    /// # Errors
    ///
    /// Il nome non è valido.
    pub fn session(&self, name: &str) -> io::Result<Session> {
        let name = ServerName::try_from(name.to_owned())
            .map_err(|error| io::Error::new(ErrorKind::InvalidInput, error))?;
        let mut connection = ClientConnection::new(Arc::clone(&self.config), name.clone())
            .map_err(io::Error::other)?;
        connection.set_buffer_limit(Some(MAX_WAITING));
        Ok(Session {
            connection,
            name,
            is_cut: false,
        })
    }
}

impl Session {
    /// Scambia con `channel`, che non deve attendere, ciò che si può. Va chiamata a ogni novità del canale e dopo ogni
    /// [`Self::write`]. Dice se è passato qualcosa.
    ///
    /// # Errors
    ///
    /// Il canale si è interrotto, oppure il server non è accettato: [`Refusal::of`] dice perché, e nessun dato del
    /// programma è partito prima. Ciò che è arrivato prima dell'interruzione si può ancora leggere.
    pub fn exchange<S: Read + Write>(&mut self, channel: &mut S) -> io::Result<bool> {
        let mut has_moved = false;
        // Chi ha già risposto a tutto può chiudere mentre gli si scrive: ciò che ha mandato prima vale ancora.
        let mut failure = None;
        while self.connection.wants_write() {
            match now(self.connection.write_tls(channel)) {
                Ok(None) => break,
                Ok(Some(0)) => failure = Some(ErrorKind::WriteZero.into()),
                Ok(Some(_)) => has_moved = true,
                Err(error) => failure = Some(error),
            }
            if failure.is_some() {
                break;
            }
        }
        // Finché resta testo da leggere non se ne riceve altro.
        while !self.is_cut && self.connection.wants_read() {
            let mut part = channel.take(PART as u64);
            match now(self.connection.read_tls(&mut part))? {
                None => break,
                Some(count) => {
                    self.is_cut = count == 0;
                    has_moved = true;
                }
            }
            if let Err(error) = self.connection.process_new_packets() {
                // Il server deve sapere perché, se può ancora ascoltare.
                let _ = self.connection.write_tls(channel);
                return Err(wrong(error));
            }
        }
        if self.is_cut && self.connection.is_handshaking() {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        failure.map_or(Ok(has_moved), Err)
    }

    /// Falso finché il server non ha dimostrato di essere quello chiesto.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        !self.connection.is_handshaking()
    }

    /// I certificati del server, quando [`Self::is_ready`].
    #[must_use]
    pub fn certificate(&self) -> Option<Certificate> {
        Certificate::new(self.connection.peer_certificates(), &self.name)
    }

    /// Il protocollo scelto dal server tra quelli di [`Client::with_protocols`].
    #[must_use]
    pub fn protocol(&self) -> Option<&str> {
        std::str::from_utf8(self.connection.alpn_protocol()?).ok()
    }

    /// Legge ciò che è arrivato. `None` se bisogna attendere, zero se il server ha concluso.
    ///
    /// # Errors
    ///
    /// [`ErrorKind::UnexpectedEof`] se il canale si è chiuso prima che il server lo dicesse.
    pub fn read(&mut self, target: &mut [u8]) -> io::Result<Option<usize>> {
        now(self.connection.reader().read(target))
    }

    /// Accetta ciò per cui c'è posto e ne restituisce la quantità.
    ///
    /// # Errors
    ///
    /// Non accade prima di [`Self::finish`].
    pub fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.connection.writer().write(data)
    }

    /// Avvisa il server che non arriverà altro.
    pub fn finish(&mut self) {
        self.connection.send_close_notify();
    }

    /// Restano dati da consegnare al canale.
    #[must_use]
    pub fn has_waiting(&self) -> bool {
        self.connection.wants_write()
    }
}

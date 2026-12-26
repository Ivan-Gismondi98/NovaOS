//! Copie di sicurezza cifrate, su un disco scelto dall'utente.
//!
//! Una cartella contiene un [`Archive`] con più copie:
//!
//! | Nome | Contenuto |
//! |---|---|
//! | [`HEADER`] | Versione, identificativo e chiave dei dati, cifrata con quella di recupero |
//! | [`BLOCKS`] | Parti dei file, cifrate. Quelle uguali si conservano una volta sola |
//! | [`COPIES`] | Un file per ogni copia, scritto per ultimo: una copia interrotta non compare |
//!
//! Senza la [`RecoveryKey`], o la chiave di accesso conservata sul computer, si vedono solo il numero e la
//! dimensione delle parti. Ogni alterazione si riconosce alla lettura.
//!
//! Un solo programma per volta può modificare un archivio.

#![forbid(unsafe_code)]

mod archive;
mod crypto;
mod index;
mod recovery;

use std::fmt;
use std::io;

pub use archive::{
    Archive, BLOCKS, COPIES, Check, Copy, CopyId, Existing, HEADER, KEEP_FOR, Report, Restored,
    Source, Totals,
};
pub use crypto::Key;
pub use index::{Entry, Kind};
pub use recovery::RecoveryKey;

/// Riempie i byte con numeri casuali.
pub type Random<'a> = &'a mut dyn FnMut(&mut [u8]) -> io::Result<()>;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// La chiave non è quella di questo archivio.
    Key,
    /// Il contenuto è incompleto o alterato.
    Damaged,
    /// La cartella non contiene un archivio, o ne contiene uno di una versione sconosciuta.
    Format,
    /// La cartella contiene già qualcosa.
    NotEmpty,
    /// Nome di una cartella da copiare vuoto, ripetuto o non valido.
    Name,
    NotFound,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Io(error) => return write!(formatter, "disco non utilizzabile: {error}"),
            Self::Key => "la chiave non è quella di queste copie",
            Self::Damaged => "copia incompleta o alterata",
            Self::Format => "nessuna copia riconosciuta in questa cartella",
            Self::NotEmpty => "la cartella non è vuota",
            Self::Name => "nome non valido",
            Self::NotFound => "non trovato",
        };
        formatter.write_str(text)
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

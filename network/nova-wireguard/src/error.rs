//! Errori di lettura. Indicano la riga, mai il suo contenuto: potrebbe essere una chiave.

use core::fmt;

/// Che cosa non va in un file di configurazione, e dove.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    /// Riga, da 1. Manca quando riguarda tutto il file.
    pub line: Option<usize>,
    pub problem: Problem,
}

/// Che cosa non va.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    TooLong,
    NotText,
    /// Né una sezione né «nome = valore».
    Syntax,
    UnknownSection,
    /// Una voce fuori dalle sezioni o sconosciuta.
    UnknownSetting,
    /// Una voce o la sezione `[Interface]` ripetuta.
    Repeated,
    /// Un solo server per configurazione.
    SeveralPeers,
    InvalidKey,
    InvalidAddress,
    InvalidEndpoint,
    InvalidNumber,
    TooMany,
    /// Manca una voce necessaria, indicata per nome.
    Missing(&'static str),
}

impl core::error::Error for Error {}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(line) = self.line {
            write!(formatter, "riga {line}: ")?;
        }
        match self.problem {
            Problem::TooLong => formatter.write_str("il file è troppo lungo"),
            Problem::NotText => formatter.write_str("non è testo UTF-8"),
            Problem::Syntax => formatter.write_str("deve essere una sezione o «nome = valore»"),
            Problem::UnknownSection => formatter.write_str("sezione sconosciuta"),
            Problem::UnknownSetting => formatter.write_str("voce sconosciuta"),
            Problem::Repeated => formatter.write_str("voce o sezione ripetuta"),
            Problem::SeveralPeers => formatter.write_str("è ammesso un solo server"),
            Problem::InvalidKey => formatter.write_str("chiave non valida"),
            Problem::InvalidAddress => formatter.write_str("indirizzo non valido"),
            Problem::InvalidEndpoint => formatter.write_str("server non valido"),
            Problem::InvalidNumber => formatter.write_str("numero non valido"),
            Problem::TooMany => formatter.write_str("troppi indirizzi"),
            Problem::Missing(name) => write!(formatter, "manca {name}"),
        }
    }
}

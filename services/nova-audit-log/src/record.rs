//! Lettura di una riga del registro.

use core::time::Duration;

use nova_supervision::is_valid_name;

use crate::Result as Outcome;
use crate::date::Date;

/// Operazione registrata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record<'a> {
    pub number: u64,
    /// Dal 1970. `None` se il computer non conosceva la data.
    pub date: Option<Duration>,
    /// Servizio che l'ha segnalata, o `NOVA` per il programma iniziale.
    pub origin: &'a str,
    pub action: &'a str,
    pub subject: &'a str,
    pub result: Outcome,
}

impl<'a> Record<'a> {
    /// `None` se la riga non segue il formato: il file può essere stato cambiato da un altro sistema.
    #[must_use]
    pub fn parse(line: &'a [u8]) -> Option<Self> {
        let line = str::from_utf8(line).ok()?;
        let mut parts = line.strip_suffix('\n').unwrap_or(line).split(' ');
        let mut next = || parts.next();
        let (number, date) = (next()?.parse().ok()?, Date::parse(next()?)?);
        let (origin, action, subject, result) = (next()?, next()?, next()?, next()?);
        let result = Outcome::ALL
            .into_iter()
            .find(|known| known.text() == result)?;
        let is_valid = next().is_none()
            && (origin == crate::journal::OWNER || is_valid_name(origin))
            && is_valid_name(action)
            && is_valid_name(subject);
        is_valid.then_some(Self {
            number,
            date: date.0,
            origin,
            action,
            subject,
            result,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_read_back() {
        let line = b"42 2027-01-01T00:00:00Z identita accesso mario vietata\n";
        let record = Record {
            number: 42,
            date: Some(Duration::from_secs(1_798_761_600)),
            origin: "identita",
            action: "accesso",
            subject: "mario",
            result: Outcome::Denied,
        };
        assert_eq!(Record::parse(line), Some(record));
        let line = b"1 - NOVA sistema-avviato sistema riuscita";
        assert!(Record::parse(line).is_some_and(|record| record.date.is_none()));
    }

    #[test]
    fn altered_lines_are_refused() {
        for line in [
            "",
            "1",
            "x - NOVA a b riuscita",
            "1 ieri NOVA a b riuscita",
            "1 - NOVA a b forse",
            "1 - Mario a b riuscita",
            "1 - NOVA a b riuscita altro",
            "1 - NOVA a  riuscita",
            "1 - NOVA a b\u{1b} riuscita",
        ] {
            assert_eq!(Record::parse(line.as_bytes()), None, "{line}");
        }
    }
}

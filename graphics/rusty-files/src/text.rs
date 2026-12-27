//! Dimensioni, date e motivi, in parole per l'utente.

use std::ffi::OsStr;
use std::io::{self, ErrorKind};
use std::path::Path;

use crate::{Failure, Fault};

/// Nome da mostrare: i caratteri che non si possono scrivere diventano un segno.
pub(crate) fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(OsStr::new("/"));
    let name = name.to_string_lossy();
    name.chars()
        .map(|letter| {
            if letter.is_control() {
                '\u{fffd}'
            } else {
                letter
            }
        })
        .collect()
}

pub(crate) fn size(bytes: u64) -> String {
    let units = ["kB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} byte");
    }
    let mut tenths = bytes / 100;
    let mut unit = 0;
    while tenths >= 10_000 && unit + 1 < units.len() {
        tenths /= 1000;
        unit += 1;
    }
    format!("{},{} {}", tenths / 10, tenths % 10, units[unit])
}

/// Giorno del calendario, da un istante in secondi dal 1970. Il fuso orario non è ancora noto al sistema.
#[must_use]
pub fn date(seconds: u64) -> String {
    let (year, month, day) = calendar(seconds);
    format!("{day:02}/{month:02}/{year}")
}

/// Anno, mese e giorno.
pub(crate) fn calendar(seconds: u64) -> (u64, u16, u16) {
    // Anni che iniziano il primo marzo, così il giorno in più è l'ultimo.
    let days = seconds / 86400 + 719_468;
    let era = days / 146_097;
    let day = days % 146_097;
    let year = (day - day / 1460 + day / 36524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    (year + era * 400 + next, month as u16, day as u16)
}

/// `1 elemento`, `3 elementi`.
pub(crate) fn count(count: usize) -> String {
    match count {
        1 => "1 elemento".into(),
        _ => format!("{count} elementi"),
    }
}

pub(crate) fn reason(error: &io::Error) -> &'static str {
    match error.kind() {
        ErrorKind::NotFound => "non c'è più.",
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "il disco è pieno.",
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => "si può soltanto leggere.",
        ErrorKind::AlreadyExists => "esiste già.",
        ErrorKind::InvalidFilename | ErrorKind::InvalidInput => "il nome non è valido.",
        ErrorKind::NotADirectory => "non è una cartella.",
        ErrorKind::FileTooLarge => "è troppo grande per questo disco.",
        _ => "il disco non risponde o ha un difetto.",
    }
}

pub(crate) fn about(path: &Path, error: &io::Error) -> String {
    format!("«{}»: {}", name(path), reason(error))
}

pub(crate) fn failure(failure: &Failure) -> String {
    match failure {
        Failure::Inside(path) => {
            format!("«{}» non può entrare in sé stessa.", name(path))
        }
        Failure::Different(path) => format!(
            "«{}»: la copia non era uguale all'originale ed è stata scartata. L'originale è intatto.",
            name(path)
        ),
        Failure::Deep(path) => {
            format!("«{}» si trova dentro a troppe cartelle.", name(path))
        }
        Failure::Special(path) => {
            format!("«{}» non è un file né una cartella.", name(path))
        }
        Failure::Leftover(path) => format!(
            "«{}» è cambiato durante lo spostamento: la copia è completa, ma l'originale resta dov'era.",
            name(path)
        ),
        Failure::Name(path) => format!(
            "«{}» ha un nome che un archivio non può contenere.",
            name(path)
        ),
        Failure::Empty(path) => format!("«{}» è vuoto.", name(path)),
        Failure::Archive(path, fault) => format!("«{}» {}", name(path), self::fault(fault)),
        Failure::File(path, error) => {
            format!("{} L'originale è intatto.", about(path, error))
        }
    }
}

/// Perché un archivio non si può usare.
pub(crate) fn fault(fault: &Fault) -> &'static str {
    match fault {
        Fault::File(error) if error.kind() == ErrorKind::NotFound => "non c'è più.",
        Fault::File(_) => "non si può leggere: il disco non risponde o ha un difetto.",
        Fault::Damaged => "è danneggiato o incompleto.",
        Fault::Protected => "è protetto da una password, che RustyFiles non può ancora usare.",
        Fault::Method => "usa una compressione che RustyFiles non conosce.",
        Fault::Name => {
            "contiene un nome non valido, che potrebbe finire fuori dalla cartella. Non è stato estratto."
        }
        Fault::Link => "contiene un collegamento ad altri file. Non è stato estratto.",
        Fault::Limit => "contiene troppi elementi.",
    }
}

/// Il motivo per cui un nome non si può usare.
pub(crate) fn check_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        Err("Scrivi un nome.")
    } else if name.contains('/') || name.contains(char::is_control) {
        Err("Il nome non può contenere «/».")
    } else if name.starts_with('.') {
        Err("Il nome non può iniziare con un punto: il file sarebbe nascosto.")
    } else if name.len() > 255 {
        Err("Il nome è troppo lungo.")
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_dates_are_readable() {
        assert_eq!(size(999), "999 byte");
        assert_eq!(size(1000), "1,0 kB");
        assert_eq!(size(999_999), "999,9 kB");
        assert_eq!(size(1_250_000), "1,2 MB");
        assert_eq!(size(u64::MAX), "18446744,0 TB");
        assert_eq!(date(0), "01/01/1970");
        assert_eq!(date(951_782_400), "29/02/2000");
        assert_eq!(date(1_798_329_600), "27/12/2026");
        assert_eq!(date(1_798_761_599), "31/12/2026");
        assert_eq!(date(1_798_761_600), "01/01/2027");
    }
}

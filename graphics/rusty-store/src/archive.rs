//! Archivi scelti dall'utente, conservati in un file di testo.

use std::fmt::Write as _;

use nova_package::PublicKey;
use nova_repository_client::Address;

/// Prima riga del file.
const HEADER: &str = "nova-archivi 1";
/// Archivi al massimo.
pub(crate) const MAX_ARCHIVES: usize = 8;

/// Un archivio di cui l'utente si fida.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archive {
    pub address: String,
    /// Chi lo gestisce: solo un elenco firmato con questa chiave viene accettato.
    pub key: PublicKey,
    /// Numero dell'ultimo elenco visto: uno precedente nasconderebbe degli aggiornamenti.
    pub number: u64,
    /// Nome scritto nell'elenco.
    pub name: String,
}

impl Archive {
    /// Indirizzo e chiave scritti dall'utente. `Err` indica quale dei due non va bene.
    pub(crate) fn parse(address: &str, key: &str) -> Result<Self, WrongField> {
        let address = address.trim();
        Address::parse(address).ok_or(WrongField::Address)?;
        // Chi pubblica una chiave può dividerla in gruppi per renderla leggibile.
        let key: String = key.chars().filter(|char| !char.is_whitespace()).collect();
        let key = PublicKey::parse(&key.to_lowercase()).ok_or(WrongField::Key)?;
        Ok(Self {
            address: address.into(),
            key,
            number: 0,
            name: String::new(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WrongField {
    Address,
    Key,
}

/// Legge il file degli archivi, senza le righe errate.
#[must_use]
pub fn read_archives(text: &str) -> Vec<Archive> {
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Vec::new();
    }
    let read = |line: &str| {
        let mut fields = line.splitn(4, ' ');
        let mut archive = {
            let key = fields.next()?;
            let number = fields.next()?.parse().ok()?;
            let archive = Archive::parse(fields.next()?, key).ok()?;
            Archive { number, ..archive }
        };
        archive.name = fields.next()?.into();
        Some(archive)
    };
    lines.filter_map(read).take(MAX_ARCHIVES).collect()
}

/// Contenuto del file degli archivi.
#[must_use]
pub fn write_archives(archives: &[Archive]) -> String {
    let mut text = format!("{HEADER}\n");
    for archive in archives {
        let Archive {
            address,
            key,
            number,
            name,
        } = archive;
        // I nomi degli elenchi firmati non contengono righe.
        let _ = writeln!(text, "{key} {number} {address} {name}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archives_survive_the_file() {
        let key = PublicKey([0xab; 32]).to_string();
        let grouped = format!(" {} {}\n", key[..32].to_uppercase(), &key[32..]);
        let mut archive = Archive::parse(" http://nova.test/app ", &grouped).unwrap();
        archive.number = 7;
        archive.name = "Il mio archivio".into();
        let archives = [
            archive.clone(),
            Archive {
                name: String::new(),
                ..archive
            },
        ];
        let text = write_archives(&archives);
        assert_eq!(read_archives(&text), archives);
        // Una riga rovinata non fa perdere le altre.
        let damaged = text.replacen(&key, "chiave", 1);
        assert_eq!(read_archives(&damaged), archives[1..]);
        assert_eq!(read_archives(""), []);
    }

    #[test]
    fn wrong_fields_are_named() {
        let key = PublicKey([1; 32]).to_string();
        for address in ["", "nova.test", "https://nova.test", "http://a b"] {
            assert_eq!(Archive::parse(address, &key), Err(WrongField::Address));
        }
        assert_eq!(
            Archive::parse("http://nova.test", &key[1..]),
            Err(WrongField::Key)
        );
    }
}

//! Ciò che resta tra una sessione e l'altra: la scelta dell'utente e l'ultima ricerca riuscita.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read, Write as _};
use std::path::Path;

use nova_update_search_control::{Choice, Found, Version};

const FILE: &str = "ricerca.txt";
const NEW: &str = "ricerca.nuovo";
/// Byte del file. Uno più lungo non lo ha scritto questo programma.
const MAX_LENGTH: u64 = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub choice: Choice,
    /// Secondi dal 1970 dell'ultima ricerca riuscita.
    pub last: Option<u64>,
    pub found: Option<Found>,
}

fn parse_version(text: &str) -> Option<Version> {
    let mut numbers = text.split('.').map(|number| number.parse().ok());
    let version = [numbers.next()??, numbers.next()??, numbers.next()??];
    numbers.next().is_none().then_some(version)
}

impl Saved {
    /// Un file assente o rovinato equivale a nessuna scelta: senza consenso non si cerca.
    #[must_use]
    pub fn load(folder: &Path) -> Self {
        let mut text = String::new();
        let read = File::open(folder.join(FILE))
            .and_then(|file| file.take(MAX_LENGTH).read_to_string(&mut text));
        read.ok()
            .and_then(|_| Self::parse(&text))
            .unwrap_or_default()
    }

    /// Un'interruzione lascia il file di prima o quello nuovo, mai uno a metà.
    pub fn store(&self, folder: &Path) -> io::Result<()> {
        let new = folder.join(NEW);
        let mut file = File::create(&new)?;
        file.write_all(self.text().as_bytes())?;
        file.sync_all()?;
        fs::rename(new, folder.join(FILE))
    }

    fn text(&self) -> String {
        let choice = match self.choice {
            Choice::Unasked => "da chiedere",
            Choice::Off => "spenta",
            Choice::Daily => "giornaliera",
        };
        let mut text = format!("scelta = {choice}\n");
        if let Some(last) = self.last {
            let _ = writeln!(text, "ultima = {last}");
        }
        if let Some(found) = self.found {
            let [major, minor, patch] = found.version;
            let _ = writeln!(text, "versione = {major}.{minor}.{patch}");
            let _ = writeln!(text, "byte = {}", found.length);
        }
        text
    }

    fn parse(text: &str) -> Option<Self> {
        let (mut saved, mut version, mut length) = (Self::default(), None, None);
        for line in text.lines() {
            let (name, value) = line.split_once(" = ")?;
            match name {
                "scelta" => {
                    saved.choice = match value {
                        "da chiedere" => Choice::Unasked,
                        "spenta" => Choice::Off,
                        "giornaliera" => Choice::Daily,
                        _ => return None,
                    }
                }
                "ultima" => saved.last = Some(value.parse().ok()?),
                "versione" => version = Some(parse_version(value)?),
                "byte" => length = Some(value.parse().ok()?),
                _ => return None,
            }
        }
        saved.found = match (version, length) {
            (Some(version), Some(length)) => Some(Found { version, length }),
            (None, None) => None,
            _ => return None,
        };
        Some(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_read_back() {
        let full = Saved {
            choice: Choice::Daily,
            last: Some(1_800_000_000),
            found: Some(Found {
                version: [1, 20, 3],
                length: 113_000_000,
            }),
        };
        let off = Saved {
            choice: Choice::Off,
            ..Saved::default()
        };
        for saved in [Saved::default(), off, full] {
            let text = saved.text();
            assert!(text.len() < MAX_LENGTH as usize);
            assert_eq!(Saved::parse(&text), Some(saved));
        }
    }

    #[test]
    fn a_damaged_file_gives_no_consent() {
        for text in [
            "scelta = sempre\n",
            "scelta = giornaliera\nultima = ieri\n",
            "scelta = giornaliera\nversione = 1.2.3\n",
            "scelta = giornaliera\nversione = 1.2\nbyte = 5\n",
            "scelta = giornaliera\nversione = 1.2.3.4\nbyte = 5\n",
            "scelta = giornaliera\n\0\0\0",
        ] {
            assert_eq!(Saved::parse(text), None, "{text}");
        }
        let folder = std::env::temp_dir().join(format!("nova-ricerca-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        assert_eq!(Saved::load(&folder), Saved::default());
        fs::write(folder.join(FILE), [0xff; 300]).unwrap();
        assert_eq!(Saved::load(&folder), Saved::default());
        let saved = Saved {
            choice: Choice::Daily,
            ..Saved::default()
        };
        saved.store(&folder).unwrap();
        assert_eq!(Saved::load(&folder), saved);
        fs::remove_dir_all(folder).unwrap();
    }
}

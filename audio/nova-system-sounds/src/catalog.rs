//! Quale file corrisponde a ogni evento e quali profili lo attivano.
//!
//! Il catalogo è `assets/audio/catalogo.txt`. Le righe hanno la forma
//! `identificatore = file profilo correzione`, dove la correzione si può omettere; quelle vuote o che iniziano con `#` si ignorano.

use alloc::vec::Vec;

use crate::attenuation::Attenuation;

/// Byte di un identificatore.
pub const MAX_ID: usize = 48;
/// Byte del percorso di un file.
pub const MAX_PATH: usize = 96;
/// Suoni di un catalogo.
pub const MAX_SOUNDS: usize = 256;

/// Il profilo più ridotto che attiva un suono. Lo attivano anche quelli successivi.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Minimal,
    Standard,
    Complete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound<'a> {
    /// Categoria ed evento, per esempio `rete.persa`. Non cambia mai.
    pub id: &'a str,
    /// Percorso nella cartella dei suoni.
    pub file: &'a str,
    pub tier: Tier,
    /// Pareggia il volume dei file originali.
    pub attenuation: Attenuation,
}

impl Sound<'_> {
    /// Vero per i suoni generici, che anche un'applicazione può chiedere. Gli avvisi e gli errori di
    /// sistema restano riservati.
    #[must_use]
    pub fn is_generic(&self) -> bool {
        matches!(
            self.id,
            "notifiche.ordinaria"
                | "notifiche.completata"
                | "notifiche.fallita"
                | "notifiche.conferma"
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Riga, contata da 1, che non si può interpretare.
    Line(usize),
    /// Identificatore o file già presente, alla riga indicata.
    Repeated(usize),
    /// Troppi suoni.
    Full,
}

/// Suoni nell'ordine del catalogo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog<'a>(Vec<Sound<'a>>);

impl<'a> Catalog<'a> {
    pub fn parse(text: &'a str) -> Result<Self, Error> {
        let mut sounds: Vec<Sound<'a>> = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let sound = parse_line(line).ok_or(Error::Line(index + 1))?;
            if sounds
                .iter()
                .any(|one| one.id == sound.id || one.file == sound.file)
            {
                return Err(Error::Repeated(index + 1));
            }
            if sounds.len() == MAX_SOUNDS {
                return Err(Error::Full);
            }
            sounds.push(sound);
        }
        Ok(Self(sounds))
    }

    #[must_use]
    pub fn sounds(&self) -> &[Sound<'a>] {
        &self.0
    }

    #[must_use]
    pub fn find(&self, id: &str) -> Option<&Sound<'a>> {
        self.0.iter().find(|sound| sound.id == id)
    }
}

fn parse_line(line: &str) -> Option<Sound<'_>> {
    let (id, rest) = line.split_once('=')?;
    let id = id.trim_end();
    let mut words = rest.split_whitespace();
    let (file, tier) = (words.next()?, words.next()?);
    let tier = match tier {
        "minimal" => Tier::Minimal,
        "standard" => Tier::Standard,
        "completo" => Tier::Complete,
        _ => return None,
    };
    let attenuation = match words.next() {
        Some(word) => Attenuation::parse(word)?,
        None => Attenuation::NONE,
    };
    let is_valid = words.next().is_none() && is_id(id) && is_path(file);
    is_valid.then_some(Sound {
        id,
        file,
        tier,
        attenuation,
    })
}

pub(crate) fn is_id(id: &str) -> bool {
    let is_name = |name: &str| {
        !name.is_empty() && name.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'-'))
    };
    let names = id.split_once('.');
    id.len() <= MAX_ID && names.is_some_and(|(category, event)| is_name(category) && is_name(event))
}

/// Accetta solo percorsi che restano nella cartella dei suoni.
fn is_path(path: &str) -> bool {
    let is_name = |name: &str| {
        !name.is_empty()
            && !name.starts_with('.')
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
    };
    path.len() <= MAX_PATH && path.ends_with(".wav") && path.split('/').all(is_name)
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::string::String;

    use super::*;

    #[test]
    fn a_catalog_is_read_in_order() {
        let text =
            "# commento\n\nrete.persa = a/B_1.wav minimal\n  rete.tornata=c.wav   completo   -7 \n";
        let catalog = Catalog::parse(text).unwrap();
        let ids: Vec<_> = catalog.sounds().iter().map(|sound| sound.id).collect();
        assert_eq!(ids, ["rete.persa", "rete.tornata"]);
        let sound = catalog.find("rete.persa").unwrap();
        assert_eq!((sound.file, sound.tier), ("a/B_1.wav", Tier::Minimal));
        assert_eq!(sound.attenuation, Attenuation::NONE);
        let other = catalog.find("rete.tornata").unwrap();
        assert_eq!(Some(other.attenuation), Attenuation::parse("-7"));
        assert_eq!(catalog.find("rete"), None);
    }

    #[test]
    fn wrong_lines_are_refused() {
        for line in [
            "rete.persa",
            "rete.persa = a.wav",
            "rete.persa = a.wav tutti",
            "rete.persa = a.wav minimal altro",
            "rete.persa = a.wav minimal 7",
            "rete.persa = a.wav minimal -7 -7",
            "rete = a.wav minimal",
            ".persa = a.wav minimal",
            "rete.persa.due = a.wav minimal",
            "Rete.persa = a.wav minimal",
            "rete.persa = a.mp3 minimal",
            "rete.persa = /a.wav minimal",
            "rete.persa = ../a.wav minimal",
            "rete.persa = a/../b.wav minimal",
            "rete.persa = a//b.wav minimal",
            "rete.persa = a\\b.wav minimal",
        ] {
            let text = format!("# prima riga\n{line}\n");
            assert_eq!(Catalog::parse(&text), Err(Error::Line(2)), "{line}");
        }
        let long = format!("rete.{} = a.wav minimal", "a".repeat(MAX_ID));
        assert_eq!(Catalog::parse(&long), Err(Error::Line(1)));
    }

    #[test]
    fn ids_and_files_appear_once() {
        for second in ["a.b = d.wav minimal", "a.c = c.wav minimal"] {
            let text = format!("a.b = c.wav minimal\n{second}");
            assert_eq!(Catalog::parse(&text), Err(Error::Repeated(2)));
        }
    }

    #[test]
    fn the_number_of_sounds_is_limited() {
        let line = |index: usize| {
            let id: String = format!("{index:03}")
                .bytes()
                .map(|digit| char::from(digit - b'0' + b'a'))
                .collect();
            format!("a.{id} = {index}.wav minimal\n")
        };
        let text: String = (0..MAX_SOUNDS).map(line).collect();
        assert_eq!(Catalog::parse(&text).unwrap().sounds().len(), MAX_SOUNDS);
        let text = text + &line(MAX_SOUNDS);
        assert_eq!(Catalog::parse(&text), Err(Error::Full));
    }
}

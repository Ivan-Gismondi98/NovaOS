//! Cartelle che un utente ha messo nel dock.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::text::{VERSION, lines};
use crate::{Error, MAX_TEXT};

pub const MAX_FOLDERS: usize = 4;
/// Byte di un percorso, al massimo: così il testo più lungo resta entro [`MAX_TEXT`].
const MAX_PATH: usize = 230;

const FOLDER: &str = "cartella";

/// Ognuna è il percorso a partire dai documenti dell'utente. Può non esserci più.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folders(Vec<String>);

/// Una cartella non è entrata nel dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unplaced {
    /// Sono già [`MAX_FOLDERS`].
    Full,
    /// Il percorso è troppo lungo, o contiene qualcosa che nel file non si può scrivere.
    Path,
}

impl Folders {
    #[must_use]
    pub fn paths(&self) -> &[String] {
        &self.0
    }

    /// Mette una cartella, o la sposta, in questo posto tra le altre. Oltre l'ultima va in fondo.
    pub fn place(&mut self, path: &str, place: usize) -> Result<(), Unplaced> {
        if !is_valid(path) {
            return Err(Unplaced::Path);
        }
        let known = self.0.iter().position(|other| other == path);
        if known.is_none() && self.0.len() == MAX_FOLDERS {
            return Err(Unplaced::Full);
        }
        self.0.retain(|other| other != path);
        self.0.insert(place.min(self.0.len()), path.into());
        Ok(())
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.0.len() {
            self.0.remove(index);
        }
    }

    /// Legge un file, che ha la stessa forma di quello delle preferenze. Una riga sconosciuta si tralascia: può
    /// venire da una versione più recente.
    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_TEXT {
            return Err(Error::Length);
        }
        let mut lines = lines(text);
        if lines.next() != Some(Ok(VERSION)) {
            return Err(Error::Version);
        }
        let mut folders = Self::default();
        for line in lines {
            let (kind, path) = line?;
            if kind != FOLDER {
                continue;
            }
            if !is_valid(path) {
                return Err(Error::Value);
            }
            if folders.0.len() == MAX_FOLDERS || folders.0.iter().any(|other| other == path) {
                return Err(Error::Line);
            }
            folders.0.push(path.into());
        }
        Ok(folders)
    }
}

/// Non esce dai documenti, e torna uguale dopo averlo letto da un file.
fn is_valid(path: &str) -> bool {
    path.len() <= MAX_PATH
        && path.trim() == path
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// Il testo di un file.
impl fmt::Display for Folders {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(formatter, "{} = {}", VERSION.0, VERSION.1)?;
        for path in &self.0 {
            writeln!(formatter, "{FOLDER} = {path}")?;
        }
        Ok(())
    }
}

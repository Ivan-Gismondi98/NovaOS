//! Un file per ogni utente.

use alloc::format;
use alloc::string::String;

use nova_preferences::{MAX_TEXT, Preferences};
use nova_program::files::{Error, FileError, Folder, Kind, Refusal};
use nova_rt::ipc::{Channel, Handle};

const TRANSFER: usize = 4 << 10;

pub(crate) struct Files(Folder);

/// Che cosa contiene la cartella per un utente.
pub(crate) enum Found {
    Nothing,
    Preferences(Preferences),
    /// Non si può leggere, o contiene valori sbagliati.
    Damaged,
}

impl Files {
    pub(crate) fn open(folder: Handle) -> Result<Self, Error> {
        Folder::new(Channel(folder), TRANSFER).map(Self)
    }

    pub(crate) fn load(&mut self, user: u32) -> Result<Found, Error> {
        // Un byte in più rivela un file troppo lungo.
        let mut content = [0; MAX_TEXT + 1];
        let length = match self.0.read_whole(path(user).as_bytes(), &mut content) {
            Ok(None) => return Ok(Found::Nothing),
            Ok(Some(length)) => length,
            Err(Error::Refused(Refusal::File(FileError::Damaged))) => return Ok(Found::Damaged),
            Err(error) => return Err(error),
        };
        let preferences = str::from_utf8(&content[..length])
            .ok()
            .and_then(|text| Preferences::parse(text).ok());
        Ok(preferences.map_or(Found::Damaged, Found::Preferences))
    }

    pub(crate) fn save(&mut self, user: u32, content: &str) -> Result<(), Error> {
        let temporary = format!("{user}.nuovo");
        let path = path(user);
        self.0
            .replace(path.as_bytes(), temporary.as_bytes(), content.as_bytes())
    }

    /// Conserva il file alterato con un altro nome, per capire che cosa è successo.
    pub(crate) fn set_aside(&mut self, user: u32) -> Result<(), Error> {
        self.0
            .rename(path(user).as_bytes(), damaged(user).as_bytes())?;
        self.0.sync()
    }

    pub(crate) fn remove(&mut self, user: u32) -> Result<(), Error> {
        for path in [path(user), damaged(user)] {
            match self.0.remove(Kind::File, path.as_bytes()) {
                Ok(()) | Err(Error::Refused(Refusal::File(FileError::NotFound))) => {}
                Err(error) => return Err(error),
            }
        }
        self.0.sync()
    }
}

fn path(user: u32) -> String {
    format!("{user}.txt")
}

fn damaged(user: u32) -> String {
    format!("{user}.alterato")
}

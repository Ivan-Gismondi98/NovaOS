//! Un file per ogni utente.

use alloc::format;
use alloc::string::String;
use alloc::vec;

use nova_program::files::{Error, FileError, Folder, Kind, Refusal};
use nova_rt::ipc::{Channel, Handle};
use nova_secrets::MAX_FILE;

const TRANSFER: usize = 64 << 10;

pub(crate) struct Files(Folder);

impl Files {
    pub(crate) fn open(folder: Handle) -> Result<Self, Error> {
        Folder::new(Channel(folder), TRANSFER).map(Self)
    }

    /// Contenuto del file, vuoto se non è un testo. `None` se non esiste.
    pub(crate) fn load(&mut self, user: u32) -> Result<Option<String>, Error> {
        let mut content = vec![0; MAX_FILE];
        match self.0.read_whole(path(user).as_bytes(), &mut content) {
            Ok(None) => Ok(None),
            Ok(Some(length)) => {
                content.truncate(length);
                Ok(Some(String::from_utf8(content).unwrap_or_default()))
            }
            Err(Error::Refused(Refusal::File(FileError::Damaged))) => Ok(Some(String::new())),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn save(&mut self, user: u32, content: &str) -> Result<(), Error> {
        let temporary = format!("{user}.nuovo");
        let path = path(user);
        self.0
            .replace(path.as_bytes(), temporary.as_bytes(), content.as_bytes())
    }

    pub(crate) fn remove(&mut self, user: u32) -> Result<(), Error> {
        match self.0.remove(Kind::File, path(user).as_bytes()) {
            Ok(()) => self.0.sync(),
            Err(Error::Refused(Refusal::File(FileError::NotFound))) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

fn path(user: u32) -> String {
    format!("{user}.txt")
}

//! I file di ogni utente.

use alloc::format;
use alloc::string::String;

use nova_preferences::MAX_TEXT;
use nova_program::files::{Error, FileError, Folder, Kind, Refusal};
use nova_rt::ipc::{Channel, Handle};

const TRANSFER: usize = 4 << 10;

pub(crate) struct Files(Folder);

/// Ciò che si conserva di un utente, in file separati: uno alterato non toglie gli altri.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Document {
    Preferences,
    Applications,
    Notifications,
    Gestures,
    Folders,
}

impl Document {
    const ALL: [Self; 5] = [
        Self::Preferences,
        Self::Applications,
        Self::Notifications,
        Self::Gestures,
        Self::Folders,
    ];

    fn path(self, user: u32) -> String {
        match self {
            Self::Preferences => format!("{user}.txt"),
            Self::Applications => format!("{user}-applicazioni.txt"),
            Self::Notifications => format!("{user}-notifiche.txt"),
            Self::Gestures => format!("{user}-gesti.txt"),
            Self::Folders => format!("{user}-cartelle.txt"),
        }
    }

    fn damaged(self, user: u32) -> String {
        match self {
            Self::Preferences => format!("{user}.alterato"),
            Self::Applications => format!("{user}-applicazioni.alterato"),
            Self::Notifications => format!("{user}-notifiche.alterato"),
            Self::Gestures => format!("{user}-gesti.alterato"),
            Self::Folders => format!("{user}-cartelle.alterato"),
        }
    }
}

/// Che cosa contiene la cartella per un utente.
pub(crate) enum Found<T> {
    Nothing,
    Content(T),
    /// Non si può leggere, o contiene valori sbagliati.
    Damaged,
}

impl Files {
    pub(crate) fn open(folder: Handle) -> Result<Self, Error> {
        Folder::new(Channel(folder), TRANSFER).map(Self)
    }

    /// `parse` restituisce `None` se il contenuto non è valido.
    pub(crate) fn load<T>(
        &mut self,
        user: u32,
        document: Document,
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> Result<Found<T>, Error> {
        // Un byte in più rivela un file troppo lungo.
        let mut content = [0; MAX_TEXT + 1];
        let path = document.path(user);
        let length = match self.0.read_whole(path.as_bytes(), &mut content) {
            Ok(None) => return Ok(Found::Nothing),
            Ok(Some(length)) => length,
            Err(Error::Refused(Refusal::File(FileError::Damaged))) => return Ok(Found::Damaged),
            Err(error) => return Err(error),
        };
        let parsed = str::from_utf8(&content[..length]).ok().and_then(parse);
        Ok(parsed.map_or(Found::Damaged, Found::Content))
    }

    pub(crate) fn save(
        &mut self,
        user: u32,
        document: Document,
        content: &str,
    ) -> Result<(), Error> {
        let temporary = format!("{user}.nuovo");
        let path = document.path(user);
        self.0
            .replace(path.as_bytes(), temporary.as_bytes(), content.as_bytes())
    }

    /// Conserva il file alterato con un altro nome, per capire che cosa è successo.
    pub(crate) fn set_aside(&mut self, user: u32, document: Document) -> Result<(), Error> {
        let (path, damaged) = (document.path(user), document.damaged(user));
        self.0.rename(path.as_bytes(), damaged.as_bytes())?;
        self.0.sync()
    }

    pub(crate) fn remove(&mut self, user: u32) -> Result<(), Error> {
        for document in Document::ALL {
            for path in [document.path(user), document.damaged(user)] {
                match self.0.remove(Kind::File, path.as_bytes()) {
                    Ok(()) | Err(Error::Refused(Refusal::File(FileError::NotFound))) => {}
                    Err(error) => return Err(error),
                }
            }
        }
        self.0.sync()
    }
}

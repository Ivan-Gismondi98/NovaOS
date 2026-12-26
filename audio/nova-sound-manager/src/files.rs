//! Preferenze e suoni scelti da ogni utente: `<utente>.txt` e `<utente>/<evento>.wav`. `ultimo.txt` contiene
//! il numero dell'ultimo entrato.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use nova_program::files::{Error, FileError, Folder, Kind, Refusal};
use nova_rt::ipc::{Channel, Handle};
use nova_system_sounds::{MAX_FILE, MAX_LENGTH, Preferences};

use crate::TRANSFER;

const LAST_USER: &[u8] = b"ultimo.txt";

/// Legge un file WAV, o `None` se non esiste. Uno troppo grande risulta danneggiato.
pub(crate) fn read_sound(folder: &mut Folder, path: &str) -> Result<Option<Vec<u8>>, Error> {
    let mut content = vec![0; MAX_FILE];
    let length = folder.read_whole(path.as_bytes(), &mut content)?;
    Ok(length.map(|length| {
        content.truncate(length);
        content
    }))
}

pub(crate) struct Files(Folder);

impl Files {
    pub(crate) fn open(folder: Handle) -> Result<Self, Error> {
        Folder::new(Channel(folder), TRANSFER).map(Self)
    }

    /// Ultimo utente entrato, di cui valgono le preferenze quando il sistema si avvia.
    pub(crate) fn last_user(&mut self) -> Result<Option<u32>, Error> {
        let mut content = [0; 16];
        match self.0.read_whole(LAST_USER, &mut content) {
            Ok(length) => Ok(length
                .and_then(|length| str::from_utf8(&content[..length]).ok())
                .and_then(|text| text.trim_end().parse().ok())),
            Err(Error::Refused(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn save_last_user(&mut self, user: u32) -> Result<(), Error> {
        if self.last_user()? == Some(user) {
            return Ok(());
        }
        let content = format!("{user}\n");
        self.0
            .replace(LAST_USER, b"ultimo.nuovo", content.as_bytes())
    }

    /// Preferenze salvate, quelle iniziali se non ce ne sono. Un file alterato si mette da parte.
    pub(crate) fn load(&mut self, user: u32) -> Result<Preferences, Error> {
        let path = format!("{user}.txt");
        let mut content = vec![0; MAX_LENGTH];
        let length = match self.0.read_whole(path.as_bytes(), &mut content) {
            Ok(None) => return Ok(Preferences::default()),
            Ok(Some(length)) => length,
            Err(Error::Refused(Refusal::File(FileError::Damaged))) => 0,
            Err(error) => return Err(error),
        };
        let text = str::from_utf8(&content[..length]).ok();
        if let Some(preferences) = text.and_then(|text| Preferences::parse(text).ok()) {
            return Ok(preferences);
        }
        log!("Preferenze dei suoni dell'utente {user} alterate");
        self.0
            .rename(path.as_bytes(), format!("{user}.alterato").as_bytes())?;
        self.0.sync()?;
        Ok(Preferences::default())
    }

    pub(crate) fn save(&mut self, user: u32, preferences: &Preferences) -> Result<(), Error> {
        let content = preferences.encode();
        self.replace(&format!("{user}.txt"), user, content.as_bytes())
    }

    pub(crate) fn sound(&mut self, user: u32, id: &str) -> Result<Option<Vec<u8>>, Error> {
        read_sound(&mut self.0, &sound_path(user, id))
    }

    pub(crate) fn save_sound(&mut self, user: u32, id: &str, content: &[u8]) -> Result<(), Error> {
        match self.0.create_directory(format!("{user}").as_bytes()) {
            Ok(()) | Err(Error::Refused(Refusal::File(FileError::Exists))) => {}
            Err(error) => return Err(error),
        }
        self.replace(&sound_path(user, id), user, content)
    }

    pub(crate) fn remove_sound(&mut self, user: u32, id: &str) -> Result<(), Error> {
        self.0.remove(Kind::File, sound_path(user, id).as_bytes())?;
        self.0.sync()
    }

    fn replace(&mut self, path: &str, user: u32, content: &[u8]) -> Result<(), Error> {
        let temporary = format!("{user}.nuovo");
        self.0
            .replace(path.as_bytes(), temporary.as_bytes(), content)
    }
}

fn sound_path(user: u32, id: &str) -> String {
    format!("{user}/{id}.wav")
}

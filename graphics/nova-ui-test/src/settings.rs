//! Preferenze del sistema, per i programmi di prova che fanno le veci della sessione.

use std::os::nova::take_service;
use std::time::Duration;

use nova_preferences_client::{Door, Error, Preferences, Request, SERVICE, Settings};
use nova_rt::ipc::{Channel, Handle};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

pub struct Connection {
    door: Door,
    settings: Settings,
}

impl Connection {
    pub fn open() -> Result<Self, String> {
        let handle = take_service(SERVICE).and_then(Handle::from_raw);
        let door = Door(Channel(handle.ok_or("servizio delle preferenze assente")?));
        let settings = door.open().map_err(|error| format!("{error:?}"))?;
        Ok(Self { door, settings })
    }

    pub fn try_change(&self, text: &str) -> Result<(), Error> {
        self.settings.perform(&Request::Change(text), TIMEOUT)
    }

    /// Un errore si vede dall'aspetto, che non cambia.
    pub fn change(&mut self, text: &str) {
        if let Err(error) = self.try_change(text) {
            println!("Preferenza non cambiata: {error:?}");
        }
    }

    pub fn read(&self) -> Result<Preferences, Error> {
        self.settings.read(TIMEOUT)
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Dopo un'interruzione del servizio.
    pub fn reopen(&mut self) -> Result<(), Error> {
        self.settings = self.door.open()?;
        Ok(())
    }
}

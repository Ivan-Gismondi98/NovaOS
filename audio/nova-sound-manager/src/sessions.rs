//! Sessioni aperte e loro preferenze.

use alloc::string::String;
use alloc::vec::Vec;

use nova_program::files::Error;
use nova_system_sounds::protocol::Refusal;
use nova_system_sounds::{Preferences, Sound};

use crate::files::Files;

struct Session {
    id: u32,
    /// Assente per un ospite, che non può salvare nulla.
    user: Option<u32>,
    preferences: Preferences,
}

pub(crate) struct Sessions {
    files: Files,
    open: Vec<Session>,
    last: u32,
    /// Valgono mentre nessuno è entrato: quelle dell'ultimo utente, ospiti esclusi.
    last_user: Option<(u32, Preferences)>,
    initial: Preferences,
}

impl Sessions {
    pub(crate) fn new(mut files: Files) -> Result<Self, Error> {
        let last_user = match files.last_user()? {
            Some(user) => Some((user, files.load(user)?)),
            None => None,
        };
        Ok(Self {
            files,
            open: Vec::new(),
            last: 0,
            last_user,
            initial: Preferences::default(),
        })
    }

    /// Restituisce il numero della sessione, mai riutilizzato.
    pub(crate) fn open(&mut self, user: Option<u32>) -> Result<u32, Error> {
        let preferences = match user {
            Some(user) => {
                match self.files.save_last_user(user) {
                    Err(problem @ Error::Refused(_)) => {
                        log!("Ultimo utente non salvato: {problem:?}");
                    }
                    result => result?,
                }
                self.files.load(user)?
            }
            None => Preferences::default(),
        };
        self.last += 1;
        self.open.push(Session {
            id: self.last,
            user,
            preferences,
        });
        Ok(self.last)
    }

    /// Falso se la sessione non esiste.
    pub(crate) fn close(&mut self, id: u32) -> bool {
        let Some(index) = self.open.iter().position(|session| session.id == id) else {
            return false;
        };
        let session = self.open.remove(index);
        if let Some(user) = session.user {
            self.last_user = Some((user, session.preferences));
        }
        true
    }

    /// Preferenze di chi usa il computer: valgono anche per gli eventi del sistema.
    pub(crate) fn current(&self) -> &Preferences {
        self.active().1
    }

    /// Utente e preferenze che valgono ora.
    fn active(&self) -> (Option<u32>, &Preferences) {
        match (self.open.last(), &self.last_user) {
            (Some(session), _) => (session.user, &session.preferences),
            (None, Some((user, preferences))) => (Some(*user), preferences),
            (None, None) => (None, &self.initial),
        }
    }

    pub(crate) fn preferences(&self, id: u32) -> Option<&Preferences> {
        let session = self.open.iter().find(|session| session.id == id);
        session.map(|session| &session.preferences)
    }

    /// File scelto dall'utente per un suono. `None` se vale quello originale, anche perché l'altro non si
    /// può leggere.
    pub(crate) fn replacement(&mut self, sound: &Sound<'_>) -> Option<Vec<u8>> {
        let (user, preferences) = self.active();
        let user = user.filter(|_| preferences.is_replaced(sound))?;
        match self.files.sound(user, sound.id) {
            Ok(Some(file)) => Some(file),
            problem => {
                log!(
                    "Suono di {} scelto dall'utente {user} assente: {problem:?}",
                    sound.id
                );
                None
            }
        }
    }

    /// Una modifica vale solo dopo essere stata salvata. Un errore esterno richiede un riavvio.
    pub(crate) fn change(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut Preferences) -> Result<(), Refusal>,
    ) -> Result<Result<(), Refusal>, Error> {
        let mut sessions = self.open.iter_mut();
        let Some(session) = sessions.find(|session| session.id == id) else {
            return Ok(Err(Refusal::NotFound));
        };
        let mut preferences = session.preferences.clone();
        if let Err(refusal) = change(&mut preferences) {
            return Ok(Err(refusal));
        }
        if let Some(user) = session.user {
            match self.files.save(user, &preferences) {
                Ok(()) => {}
                Err(Error::Refused(_)) => return Ok(Err(Refusal::Storage)),
                Err(error) => return Err(error),
            }
        }
        session.preferences = preferences;
        Ok(Ok(()))
    }

    /// Salva un file già controllato e lo usa al posto dell'originale.
    pub(crate) fn replace(
        &mut self,
        id: u32,
        sound: &Sound<'_>,
        file: &[u8],
    ) -> Result<Result<(), Refusal>, Error> {
        let Some(user) = self.user(id) else {
            return Ok(Err(Refusal::Denied));
        };
        match self.files.save_sound(user, sound.id, file) {
            Ok(()) => {}
            Err(Error::Refused(_)) => return Ok(Err(Refusal::Storage)),
            Err(error) => return Err(error),
        }
        self.change(id, |preferences| {
            let changed = preferences.set_replaced(sound, true);
            changed.map_err(|_| Refusal::Storage)
        })
    }

    /// Esegue una modifica che può lasciare inutilizzati dei file dell'utente, e li elimina.
    pub(crate) fn restore(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut Preferences) -> Result<(), Refusal>,
    ) -> Result<Result<(), Refusal>, Error> {
        let replaced = |sessions: &Self| -> Vec<String> {
            let preferences = sessions.preferences(id).into_iter();
            preferences
                .flat_map(Preferences::replaced)
                .map(String::from)
                .collect()
        };
        let before = replaced(self);
        let result = self.change(id, change)?;
        let after = replaced(self);
        if let Some(user) = self.user(id) {
            for name in before.iter().filter(|name| !after.contains(name)) {
                // Resta solo un file che nessuno usa.
                if let Err(problem) = self.files.remove_sound(user, name) {
                    log!("Suono {name} dell'utente {user} non eliminato: {problem:?}");
                }
            }
        }
        Ok(result)
    }

    fn user(&self, id: u32) -> Option<u32> {
        let session = self.open.iter().find(|session| session.id == id);
        session.and_then(|session| session.user)
    }
}

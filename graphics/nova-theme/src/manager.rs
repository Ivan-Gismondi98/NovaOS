use crate::{MinuteOfDay, Preferences, ResolvedTheme, Theme, ThemeError};

/// Esito di una richiesta di cambiamento.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Unchanged,
    /// Nuova revisione da ridisegnare.
    Published(u64),
}

/// Conserva il tema attivo e pubblica una nuova revisione solo quando qualcosa cambia.
///
/// È la logica del futuro servizio: la comunicazione con le applicazioni e il
/// salvataggio nel profilo utente richiedono IPC e filesystem e non sono presenti.
#[derive(Clone, Debug)]
pub struct ThemeManager<'a> {
    themes: &'a [Theme],
    preferences: Preferences,
    current: ResolvedTheme,
    revision: u64,
}

impl<'a> ThemeManager<'a> {
    pub fn new(
        themes: &'a [Theme],
        preferences: Preferences,
        now: MinuteOfDay,
    ) -> Result<Self, ThemeError> {
        Ok(Self {
            themes,
            preferences,
            current: preferences.resolve(themes, now)?,
            revision: 1,
        })
    }

    pub fn current(&self) -> &ResolvedTheme {
        &self.current
    }

    pub fn preferences(&self) -> &Preferences {
        &self.preferences
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Applica nuove preferenze. In caso di errore restano attive quelle precedenti.
    pub fn apply(
        &mut self,
        preferences: Preferences,
        now: MinuteOfDay,
    ) -> Result<Change, ThemeError> {
        let resolved = preferences.resolve(self.themes, now)?;
        self.preferences = preferences;
        if resolved == self.current {
            return Ok(Change::Unchanged);
        }
        self.current = resolved;
        self.revision += 1;
        Ok(Change::Published(self.revision))
    }

    /// Aggiorna il tema automatico all'ora indicata.
    pub fn update_time(&mut self, now: MinuteOfDay) -> Result<Change, ThemeError> {
        self.apply(self.preferences, now)
    }
}

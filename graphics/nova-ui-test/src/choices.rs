//! Su Linux fa le veci dei servizi delle preferenze e grafico: applica le richieste dell'applicazione e le risponde
//! con il nuovo aspetto.

use std::cell::RefCell;
use std::rc::Rc;

use nova_display_protocol::{Appearance, EventKind};
use nova_preferences::Preferences;
use nova_ui::theme::{MinuteOfDay, ResolvedTheme, ThemeError};

use crate::Ask;

const NOON: MinuteOfDay = match MinuteOfDay::new(12, 0) {
    Some(noon) => noon,
    None => panic!("mezzogiorno esiste"),
};

/// Tema e descrizione per i programmi, a mezzogiorno.
pub fn theme(preferences: &Preferences) -> Result<(ResolvedTheme, Appearance), ThemeError> {
    // Lo indica `nova-dev` quando la macchina virtuale usa il processore reale.
    let automatic = std::env::var_os("NOVA_TRASPARENZA").is_some();
    preferences.at(NOON, automatic)
}

/// Temi che il servizio grafico può scegliere: dove le preferenze lasciano decidere al sistema, la trasparenza dipende
/// dalla velocità del computer.
pub fn possible(preferences: &Preferences) -> Result<[ResolvedTheme; 2], ThemeError> {
    let theme = |automatic| Ok(preferences.at(NOON, automatic)?.0);
    Ok([theme(false)?, theme(true)?])
}

#[derive(Default)]
pub struct Choices {
    preferences: Preferences,
    requests: Rc<RefCell<Vec<String>>>,
}

impl Choices {
    /// Da consegnare all'applicazione.
    pub fn ask(&self) -> Ask {
        let requests = Rc::clone(&self.requests);
        Box::new(move |text| requests.borrow_mut().push(text.into()))
    }

    /// L'evento da inviare dopo le ultime richieste. `None` se non è cambiato nulla.
    pub fn answer(&mut self) -> Option<EventKind> {
        let before = self.preferences;
        for text in self.requests.take() {
            // Una scelta sbagliata non ha effetto, come nel servizio.
            if let Ok(preferences) = self.preferences.changed(&text) {
                self.preferences = preferences;
            }
        }
        if self.preferences == before {
            return None;
        }
        let (_, appearance) = theme(&self.preferences).ok()?;
        Some(EventKind::Styled(appearance))
    }
}

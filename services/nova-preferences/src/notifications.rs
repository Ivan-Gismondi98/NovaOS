//! Come un utente vuole ricevere le notifiche.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use nova_permissions::is_valid_name;

use crate::text::{VERSION, lines};
use crate::{Error, MAX_TEXT};

/// Applicazioni senza avvisi, al massimo.
pub const MAX_MUTED: usize = 20;

const QUIET: &str = "non-disturbare";
const MUTED: &str = "silenziata";

/// Ciò che non compare subito sullo schermo resta comunque nell'elenco delle notifiche.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notifications {
    /// Non disturbare: nessuna notifica compare da sola.
    pub is_quiet: bool,
    /// Identificativi delle applicazioni di cui non compaiono. Possono non essere più installate.
    muted: Vec<String>,
}

impl Notifications {
    #[must_use]
    pub fn is_muted(&self, name: &str) -> bool {
        self.muted.iter().any(|muted| muted == name)
    }

    /// Silenzia un'applicazione, o ne mostra di nuovo gli avvisi. Oltre [`MAX_MUTED`] prende il posto di quella
    /// silenziata da più tempo.
    pub fn toggle_muted(&mut self, name: &str) {
        if self.is_muted(name) {
            self.muted.retain(|muted| muted != name);
            return;
        }
        if self.muted.len() == MAX_MUTED {
            self.muted.remove(0);
        }
        self.muted.push(name.into());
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
        let mut notifications = Self::default();
        let mut has_quiet = false;
        for line in lines {
            match line? {
                (QUIET, _) if has_quiet => return Err(Error::Line),
                (QUIET, value) => {
                    has_quiet = true;
                    notifications.is_quiet = match value {
                        "attivo" => true,
                        "spento" => false,
                        _ => return Err(Error::Value),
                    };
                }
                (MUTED, name) => {
                    if !is_valid_name(name) {
                        return Err(Error::Value);
                    }
                    if notifications.muted.len() == MAX_MUTED || notifications.is_muted(name) {
                        return Err(Error::Line);
                    }
                    notifications.muted.push(name.into());
                }
                _ => {}
            }
        }
        Ok(notifications)
    }
}

/// Il testo di un file.
impl fmt::Display for Notifications {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(formatter, "{} = {}", VERSION.0, VERSION.1)?;
        let quiet = if self.is_quiet { "attivo" } else { "spento" };
        writeln!(formatter, "{QUIET} = {quiet}")?;
        for name in &self.muted {
            writeln!(formatter, "{MUTED} = {name}")?;
        }
        Ok(())
    }
}

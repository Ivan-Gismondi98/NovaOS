//! Ciò che la finestra chiede al sistema.

use nova_permissions::Resource;
use nova_preferences::{Gestures, Preferences};

/// Servizi del sistema, o le loro veci nelle prove. Gli errori sono frasi per l'utente.
pub trait Services {
    fn preferences(&mut self) -> Result<Preferences, String>;

    /// Cambia una o più preferenze, nel formato di [`Preferences::changed`].
    fn change(&mut self, text: &str) -> Result<(), String>;

    /// Come usare mouse, tasti e gesti.
    fn gestures(&mut self) -> Result<Gestures, String>;

    /// Come [`Self::change`], nel formato di [`Gestures::changed`].
    fn change_gestures(&mut self, text: &str) -> Result<(), String>;

    /// Applicazioni installate, in ordine di nome.
    fn applications(&mut self) -> Vec<Entry>;

    /// Registra la scelta su un permesso, anche per le prossime sessioni.
    fn choose(&mut self, name: &str, resource: Resource, is_allowed: bool) -> Result<(), String>;

    /// Nome e valore di ciò che si sa sul computer.
    fn facts(&mut self) -> Vec<(String, String)>;
}

/// Applicazione installata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Identificativo.
    pub name: String,
    /// Nome per l'utente.
    pub title: String,
    pub permissions: Vec<Permission>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permission {
    pub resource: Resource,
    /// Perché lo chiede, con le parole dell'applicazione.
    pub reason: String,
    pub grant: Grant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grant {
    Allowed,
    Denied,
    /// L'utente non ha ancora scelto: l'applicazione non lo ha.
    Undecided,
    /// Si può concedere solo per una sessione, quando l'applicazione lo chiede.
    SessionOnly,
}

/// Nome e valore di ciò che si sa sul computer, con la versione di questo programma, che è quella del sistema.
#[must_use]
pub fn facts(architecture: &str) -> Vec<(String, String)> {
    vec![
        ("Sistema".into(), "NOVA OS".into()),
        ("Versione".into(), env!("CARGO_PKG_VERSION").into()),
        ("Architettura".into(), architecture.into()),
    ]
}

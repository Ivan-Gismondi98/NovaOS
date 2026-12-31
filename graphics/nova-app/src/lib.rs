//! Libreria per scrivere applicazioni di NOVA OS.
//!
//! Un'applicazione è un programma Rust normale: file, rete, thread e orologio sono quelli della libreria standard. Questa
//! libreria aggiunge ciò che la libreria standard non ha: la [finestra](run), i [file scelti dall'utente](files), il
//! [suono](sound), le [immagini dello schermo](screen), le [domande al modello linguistico](intelligence), i
//! [segreti](secrets) e i [servizi](service) che un pacchetto offre agli altri.
//!
//! **Sperimentale.** Fino alla versione 1.0 ogni versione minore può cambiare queste interfacce, e lo indica nelle note.
//!
//! Su un altro sistema il programma si compila e la schermata si può provare con [`ui::View`], ma ciò che chiede un
//! servizio risponde [`Error::NotNova`].

#![forbid(unsafe_code)]

use std::fmt;

pub use nova_ui as ui;
pub use nova_ui::Application;

pub mod files;
pub mod folders;
pub mod intelligence;
pub mod screen;
pub mod secrets;
pub mod service;
pub mod sound;
#[cfg(target_os = "nova")]
mod system;

// Dà numeri casuali alle librerie che usano `getrandom`.
#[cfg(target_os = "nova")]
use nova_getrandom as _;

/// Perché una richiesta al sistema non è riuscita.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Il programma non è in esecuzione su NOVA OS.
    NotNova,
    /// Il servizio manca, non risponde o si è interrotto.
    Unavailable,
    /// L'utente non ha concesso il permesso, oppure `applicazione.txt` non lo chiede.
    Denied,
    /// L'utente tiene spenta questa funzione, oppure non l'ha ancora preparata.
    Disabled,
    /// Una richiesta uguale attende ancora una risposta, oppure ce ne sono già troppe.
    Busy,
    /// La richiesta non rispetta i limiti indicati nella documentazione.
    Invalid,
    /// La finestra non si è potuta aprire o si è interrotta.
    Window(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotNova => "questo programma funziona solo su NOVA OS",
            Self::Unavailable => "il servizio non risponde",
            Self::Denied => "manca il permesso",
            Self::Disabled => "la funzione è spenta nelle Impostazioni",
            Self::Busy => "una richiesta è già in corso",
            Self::Invalid => "richiesta non valida",
            Self::Window(reason) => reason,
        })
    }
}

impl std::error::Error for Error {}

/// La finestra di un'applicazione, con le dimensioni in punti.
#[derive(Clone, Copy, Debug)]
pub struct Window<'a> {
    pub title: &'a str,
    pub size: (u32, u32),
    /// Più piccola di così l'utente non può farla.
    pub minimum: (u32, u32),
}

/// Mostra l'applicazione finché l'utente non chiude la finestra.
///
/// Se il servizio grafico si interrompe la finestra torna con il suo contenuto. Un programma ha una finestra sola.
pub fn run(window: &Window<'_>, application: &mut dyn Application) -> Result<(), Error> {
    #[cfg(target_os = "nova")]
    return system::run(window, application);
    #[cfg(not(target_os = "nova"))]
    {
        let _ = (window, application);
        Err(Error::NotNova)
    }
}

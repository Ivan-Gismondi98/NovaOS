//! Domande al modello linguistico del computer, con il permesso `intelligenza`.
//!
//! Il modello lo sceglie e lo accende l'utente, e la domanda non lascia il computer. Con la domanda di un'applicazione il
//! modello non riceve né documenti né altri dati dell'utente, e il sistema non la ricorda: conta solo ciò che c'è scritto.
//!
//! La risposta si forma un poco alla volta, da secondi a minuti. Dopo [`ask`] si chiede [`answer`] ogni tanto, per esempio in
//! [`Application::work`](crate::Application::work).
//!
//! **Una risposta può essere sbagliata**, e un testo ricevuto da altri può contenere ordini per il modello. Non va eseguita:
//! prima di cambiare qualcosa si mostra all'utente e si aspetta la sua conferma.

use crate::Error;

/// Byte di una domanda, al massimo.
pub const MAX_QUESTION: usize = nova_intelligence_protocol::MAX_QUESTION;

/// Ciò che il modello ha scritto finora.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub progress: Progress,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Progress {
    /// Non c'è una domanda, oppure l'utente ha spento l'intelligenza artificiale.
    #[default]
    Idle,
    /// Il modello si sta caricando in memoria.
    Loading,
    /// Sta scrivendo.
    Answering,
    Complete,
    /// Si è fermato prima della fine: la risposta era troppo lunga, oppure l'hai fermata tu o l'utente.
    Cut,
    /// Non è riuscito: per esempio non basta la memoria.
    Failed,
}

impl Progress {
    /// Vero se arriverà altro testo.
    #[must_use]
    pub fn is_running(self) -> bool {
        matches!(self, Self::Loading | Self::Answering)
    }
}

/// Fa una domanda, che prende il posto di quella precedente di questa applicazione. Non attende la risposta.
///
/// Senza il permesso risponde [`Error::Denied`]. Se l'utente tiene spenta l'intelligenza artificiale, o non ha scelto un
/// modello, [`Error::Disabled`]. Se il modello sta già rispondendo, anche a un altro programma, [`Error::Busy`]: si può
/// riprovare. Se la domanda è vuota o supera [`MAX_QUESTION`], [`Error::Invalid`].
pub fn ask(question: &str) -> Result<(), Error> {
    if question.trim().is_empty() || question.len() > MAX_QUESTION {
        return Err(Error::Invalid);
    }
    #[cfg(target_os = "nova")]
    return crate::system::ask_model(question);
    #[cfg(not(target_os = "nova"))]
    Err(Error::NotNova)
}

/// La risposta all'ultima domanda, per intero fin dove è arrivata. Non attende.
pub fn answer() -> Result<Answer, Error> {
    #[cfg(target_os = "nova")]
    return crate::system::model_answer();
    #[cfg(not(target_os = "nova"))]
    Err(Error::NotNova)
}

/// Ferma la risposta. Ciò che è già arrivato resta.
pub fn stop() -> Result<(), Error> {
    #[cfg(target_os = "nova")]
    return crate::system::stop_model();
    #[cfg(not(target_os = "nova"))]
    Err(Error::NotNova)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_question_does_not_leave_the_application() {
        for wrong in ["", " \n", &"è".repeat(MAX_QUESTION / 2 + 1)] {
            assert_eq!(ask(wrong), Err(Error::Invalid));
        }
        assert_eq!(ask("Che ore sono?"), Err(Error::NotNova));
    }
}

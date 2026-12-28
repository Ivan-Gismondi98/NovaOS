//! File che l'utente sceglie, senza chiedere il permesso sui documenti.
//!
//! La finestra di scelta è del sistema: l'applicazione non vede le cartelle, e riceve una copia del solo file scelto. La
//! risposta non è immediata: [`Opening::take`] e [`Saving::take`] si chiamano da
//! [`Application::work`](crate::Application::work), con una breve [`pause`](crate::Application::pause).

use crate::Error;

/// Copia di un file scelto dall'utente. Il nome non dice in quale cartella si trova.
#[derive(Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub content: Vec<u8>,
}

/// Risposta dell'utente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer<T> {
    /// La finestra è ancora aperta.
    Waiting,
    /// L'utente ha rinunciato, o la finestra si è interrotta.
    Cancelled,
    Done(T),
}

/// Il contenuto non deve finire nei registri.
impl std::fmt::Debug for File {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "File({} byte)", self.content.len())
    }
}

/// Finestra con cui l'utente sceglie un file da aprire.
#[derive(Debug)]
pub struct Opening(Inner);

/// Finestra con cui l'utente sceglie dove salvare un file.
#[derive(Debug)]
pub struct Saving(Inner);

#[cfg(target_os = "nova")]
type Inner = nova_file_choice::Pending;
#[cfg(not(target_os = "nova"))]
type Inner = std::convert::Infallible;

/// Chiede un file con una di queste estensioni, per esempio `["txt", "md"]`, lungo al massimo `max_length` byte. Senza
/// estensioni va bene ogni file.
///
/// Va chiamata dopo l'inizio di [`run`](crate::run).
pub fn open(endings: &[&str], max_length: u32) -> Result<Opening, Error> {
    #[cfg(target_os = "nova")]
    return crate::system::open_file(endings, max_length).map(Opening);
    #[cfg(not(target_os = "nova"))]
    {
        let _ = (endings, max_length);
        Err(Error::NotNova)
    }
}

/// Chiede dove salvare un file, proponendo un nome.
///
/// Va chiamata dopo l'inizio di [`run`](crate::run).
pub fn save(name: &str, content: &[u8]) -> Result<Saving, Error> {
    #[cfg(target_os = "nova")]
    return crate::system::save_file(name, content).map(Saving);
    #[cfg(not(target_os = "nova"))]
    {
        let _ = (name, content);
        Err(Error::NotNova)
    }
}

impl Opening {
    /// Non attende. Dopo [`Answer::Done`] o [`Answer::Cancelled`] non serve più.
    #[must_use]
    pub fn take(&self) -> Answer<File> {
        #[cfg(target_os = "nova")]
        return answer(self.0.take().map(|chosen| {
            chosen.map(|chosen| File {
                name: chosen.name,
                content: chosen.content,
            })
        }));
        #[cfg(not(target_os = "nova"))]
        match self.0 {}
    }
}

impl Saving {
    /// Come [`Opening::take`], con il nome che l'utente ha dato al file.
    #[must_use]
    pub fn take(&self) -> Answer<String> {
        #[cfg(target_os = "nova")]
        return answer(self.0.saved());
        #[cfg(not(target_os = "nova"))]
        match self.0 {}
    }
}

#[cfg(target_os = "nova")]
fn answer<T>(received: Option<Option<T>>) -> Answer<T> {
    match received {
        None => Answer::Waiting,
        Some(None) => Answer::Cancelled,
        Some(Some(value)) => Answer::Done(value),
    }
}

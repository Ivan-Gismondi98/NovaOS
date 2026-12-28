//! Ciò che serve di un filesystem.

use alloc::string::String;
use alloc::vec::Vec;

/// Cartella delle applicazioni. I percorsi partono da qui.
///
/// Le modifiche avvengono nell'ordine in cui sono chieste: dopo un'interruzione restano tutte quelle
/// precedenti all'ultimo [`Self::sync`] e, forse, le prime tra quelle successive.
pub trait Storage {
    type Error;

    fn exists(&mut self, path: &str) -> Result<bool, Self::Error>;

    /// Contenuto di un file. `None` se non esiste o supera `limit` byte.
    fn read(&mut self, path: &str, limit: usize) -> Result<Option<Vec<u8>>, Self::Error>;

    /// Consegna a `take` il contenuto di un file, in ordine. Se il file non esiste non la chiama.
    fn read_parts(&mut self, path: &str, take: &mut dyn FnMut(&[u8])) -> Result<(), Self::Error>;

    /// Nomi in una cartella, vuota per quella principale. Quelli che non sono testo si ignorano.
    fn list(&mut self, path: &str) -> Result<Vec<String>, Self::Error>;

    /// Crea una cartella, se non esiste. Quella che la contiene c'è già.
    fn create_directory(&mut self, path: &str) -> Result<(), Self::Error>;

    /// Aggiunge dati alla fine di un file, che viene creato se non esiste.
    fn append(&mut self, path: &str, data: &[u8]) -> Result<(), Self::Error>;

    /// Sostituisce il contenuto di un file in un solo passo.
    fn write(&mut self, path: &str, data: &[u8]) -> Result<(), Self::Error>;

    /// Sposta un file o una cartella. La destinazione non esiste.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), Self::Error>;

    /// Elimina un file, o una cartella con tutto il contenuto. Non è un errore se non esiste.
    ///
    /// L'eliminazione di una cartella può interrompersi a metà.
    fn remove(&mut self, path: &str) -> Result<(), Self::Error>;

    fn sync(&mut self) -> Result<(), Self::Error>;
}

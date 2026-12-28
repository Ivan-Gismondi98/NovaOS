//! Password, chiavi e altri segreti dell'applicazione, cifrati per ogni utente.
//!
//! Nessun'altra applicazione li può leggere. Un ospite non ne può conservare.

use crate::Error;

/// Segreto con questo nome, o `None` se non c'è.
pub fn get(name: &str) -> Result<Option<Vec<u8>>, Error> {
    #[cfg(target_os = "nova")]
    return crate::system::get_secret(name);
    #[cfg(not(target_os = "nova"))]
    {
        let _ = name;
        Err(Error::NotNova)
    }
}

/// Conserva un segreto, al posto di quello con lo stesso nome.
pub fn put(name: &str, value: &[u8]) -> Result<(), Error> {
    #[cfg(target_os = "nova")]
    return crate::system::put_secret(name, value);
    #[cfg(not(target_os = "nova"))]
    {
        let _ = (name, value);
        Err(Error::NotNova)
    }
}

/// Elimina un segreto. Se non c'è non succede nulla.
pub fn remove(name: &str) -> Result<(), Error> {
    #[cfg(target_os = "nova")]
    return crate::system::remove_secret(name);
    #[cfg(not(target_os = "nova"))]
    {
        let _ = name;
        Err(Error::NotNova)
    }
}

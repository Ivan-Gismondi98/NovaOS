//! Accesso a un archivio di pacchetti tramite la rete.
//!
//! L'archivio è una cartella pubblicata da un server qualsiasi. Con `https` la connessione è cifrata, con TLS 1.3
//! e le autorità riconosciute da Mozilla. Con `http` chi la osserva può sapere che cosa si scarica, ma non può
//! cambiarlo, perché indice e pacchetti sono comunque firmati.

#![forbid(unsafe_code)]

mod http;
#[cfg(target_os = "nova")]
mod install;
mod revoked;

use std::io::{self, Read};

use nova_app_manifest::Processor;
use nova_package::{PREFIX, Package, PublicKey};
use nova_repository::{Entry, FILE, Index, MAX_LENGTH};

pub use http::{Address, Body};
#[cfg(target_os = "nova")]
pub use install::{InstallError, install, installed};

#[derive(Debug)]
pub enum Error {
    /// Il server non risponde, o la connessione si è interrotta.
    Network(io::Error),
    /// Il server non ha il file. Contiene il codice HTTP.
    Status(u16),
    /// La risposta non segue il protocollo o supera i limiti.
    Response,
    Index(nova_repository::Error),
    Package(nova_package::Error),
    /// Il pacchetto non è quello descritto nell'indice.
    Mismatch,
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Network(error)
    }
}

/// Scarica l'indice, che deve essere firmato da `key`, e ne tiene ciò che si può usare su questo computer. `last` è il
/// numero dell'ultimo visto e `now` l'ora in secondi dal 1970.
pub fn index(address: &Address, key: &PublicKey, last: u64, now: u64) -> Result<Index, Error> {
    let (length, content) = address.get(FILE)?;
    if length > MAX_LENGTH as u64 {
        return Err(Error::Response);
    }
    let mut data = Vec::new();
    content.take(length).read_to_end(&mut data)?;
    if data.len() as u64 != length {
        return Err(Error::Network(io::ErrorKind::UnexpectedEof.into()));
    }
    let index = Index::parse(&data, key, last, now).map_err(Error::Index)?;
    Ok(index.for_processor(Processor::OWN))
}

/// Pacchetto di cui è già arrivata l'intestazione. Il contenuto si legge da qui.
pub struct Download {
    pub package: Package,
    pub head: Vec<u8>,
    content: io::Take<Body>,
}

/// Comincia a scaricare un pacchetto e controlla che sia quello descritto nell'indice.
pub fn download(address: &Address, entry: &Entry) -> Result<Download, Error> {
    let (length, mut stream) = address.get(&entry.path)?;
    let mut prefix = [0; PREFIX];
    stream.read_exact(&mut prefix)?;
    let mut head = vec![0; nova_package::head_length(&prefix).map_err(Error::Package)?];
    let (first, rest) = head.split_at_mut(PREFIX);
    first.copy_from_slice(&prefix);
    stream.read_exact(rest)?;
    let package = Package::parse(&head).map_err(Error::Package)?;
    let expected = head.len() as u64 + package.content_length();
    if package.key != entry.key
        || package.manifest_text != entry.manifest_text
        || length != expected
        || length != entry.length
    {
        return Err(Error::Mismatch);
    }
    Ok(Download {
        content: stream.take(package.content_length()),
        package,
        head,
    })
}

impl Read for Download {
    /// Zero indica la fine: se è arrivata troppo presto è un errore.
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.content.read(buffer)?;
        if count == 0 && !buffer.is_empty() && self.content.limit() > 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests;

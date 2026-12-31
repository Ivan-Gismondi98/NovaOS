//! Ricerca e scaricamento delle nuove versioni del sistema.
//!
//! L'annuncio e le immagini stanno in una cartella pubblicata da un server HTTP qualsiasi. Chi usa questa libreria
//! non può modificare il sistema: consegna ciò che arriva al servizio `aggiornamenti`, che ripete tutti i controlli.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod install;

use std::io::{self, Read};

use nova_boot_slots::Version;
use nova_package::PublicKey;
use nova_repository_client::Body;
use nova_system_image::{
    Announcement, AnnouncementError, Image, ImageError, PREFIX, Processor, head_length,
};

#[cfg(target_os = "nova")]
pub use install::{InstallError, install};
pub use nova_repository_client::Address;

#[derive(Debug)]
pub enum Error {
    Download(nova_repository_client::Error),
    Announcement(AnnouncementError),
    Image(ImageError),
    /// L'immagine non è quella annunciata.
    Mismatch,
}

impl From<nova_repository_client::Error> for Error {
    fn from(error: nova_repository_client::Error) -> Self {
        Self::Download(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Download(error.into())
    }
}

/// Dove si trovano le nuove versioni, e la chiave con cui sono firmate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub address: Address,
    pub key: PublicKey,
}

impl Source {
    /// Legge `indirizzo chiave`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (address, key) = text.trim().split_once(' ')?;
        Some(Self {
            address: Address::parse(address)?,
            key: PublicKey::parse(key)?,
        })
    }

    /// Versione più recente, se è successiva a `current`. `now` è l'ora in secondi dal 1970.
    pub fn check(&self, current: Version, now: u64) -> Result<Option<Announcement>, Error> {
        let (length, mut content) = self.address.get(&Announcement::file(Processor::OWN))?;
        if length != Announcement::LENGTH as u64 {
            return Err(Error::Announcement(AnnouncementError::Format));
        }
        let mut data = [0; Announcement::LENGTH];
        content.read_exact(&mut data)?;
        let announcement =
            Announcement::parse(&data, &self.key, now).map_err(Error::Announcement)?;
        if announcement.processor != Processor::OWN {
            return Err(Error::Announcement(AnnouncementError::Format));
        }
        Ok(Some(announcement).filter(|new| new.version > current))
    }

    /// Comincia a scaricare un'immagine e controlla che sia quella annunciata.
    pub fn download(&self, announcement: &Announcement) -> Result<Download, Error> {
        let (length, mut content) = self.address.get(&announcement.image())?;
        let mut head = vec![0; PREFIX];
        content.read_exact(&mut head)?;
        let prefix = head.first_chunk().ok_or(Error::Mismatch)?;
        head.resize(head_length(prefix).map_err(Error::Image)?, 0);
        content.read_exact(&mut head[PREFIX..])?;
        let image = Image::parse(&head, &self.key).map_err(Error::Image)?;
        let expected = head.len() as u64 + image.content_length();
        if image.version != announcement.version
            || length != expected
            || announcement.length != expected
        {
            return Err(Error::Mismatch);
        }
        Ok(Download {
            content: content.take(image.content_length()),
            head,
        })
    }
}

/// Immagine di cui è già arrivata l'intestazione. Il contenuto si legge da qui.
pub struct Download {
    pub head: Vec<u8>,
    content: io::Take<Body>,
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

//! Archivi di pacchetti: un indice firmato e i pacchetti che elenca.
//!
//! L'indice contiene il manifesto di ogni applicazione, così si può scegliere senza scaricare nulla.
//!
//! | Byte | Contenuto |
//! |---|---|
//! | 8 | [`MAGIC`], che comprende la versione del formato |
//! | 64 | Firma Ed25519 di tutto il resto, preceduto da [`MAGIC`] |
//! | 8 + 8 | Numero dell'indice e scadenza, in secondi dal 1970 |
//! | 1 | Byte del nome dell'archivio, poi il nome |
//! | | Per ogni pacchetto: chiave di chi lo pubblica, lunghezza del file (8), byte del percorso (2) e del manifesto (4), percorso, manifesto |
//!
//! Il numero cresce a ogni modifica: chi ha già visto un indice ne rifiuta uno precedente. La scadenza
//! impedisce di nascondere a lungo gli aggiornamenti.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod plan;

use alloc::string::String;
use alloc::vec::Vec;

use nova_app_manifest::{Kind, Manifest, Processor};
use nova_package::{PublicKey, SIGNATURE, SecretKey};

pub use plan::{Installed, PlanError};

/// Inizio di ogni indice. L'ultimo byte è la versione del formato.
pub const MAGIC: [u8; 8] = *b"NOVAIDX\x01";
/// Nome del file dell'indice nella cartella dell'archivio.
pub const FILE: &str = "indice.nova";
/// Byte di un indice: chi lo legge lo tiene tutto in memoria.
pub const MAX_LENGTH: usize = 2 << 20;
/// Byte di un percorso.
const MAX_PATH: usize = 255;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Non è un indice, o il formato è più recente di questo programma.
    Format,
    /// Non è firmato dalla chiave attesa.
    Signature,
    /// Contenuto errato o troppo lungo.
    Content,
    /// È precedente a uno già visto.
    Old,
    Expired,
}

/// Pacchetto di un archivio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub manifest: Manifest,
    /// Testo da cui viene [`Self::manifest`].
    pub manifest_text: String,
    /// Chi pubblica l'applicazione: il pacchetto deve avere questa firma.
    pub key: PublicKey,
    /// Byte del pacchetto.
    pub length: u64,
    /// Relativo alla cartella dell'archivio.
    pub path: String,
}

impl Entry {
    /// Ciò che distingue un pacchetto dagli altri dell'archivio.
    #[must_use]
    pub fn place(&self) -> (&str, Processor) {
        (&self.manifest.name, self.manifest.processor)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Index {
    pub name: String,
    pub number: u64,
    /// Secondi dal 1970.
    pub expires: u64,
    /// In ordine di identificativo e di processore, uno per ogni coppia.
    pub entries: Vec<Entry>,
}

/// Lettere, cifre e pochi segni: il percorso entra così com'è in un indirizzo.
#[must_use]
pub fn is_valid_path(path: &str) -> bool {
    path.len() <= MAX_PATH
        && nova_package::is_valid_path(path)
        && path
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._/".contains(&byte))
}

impl Index {
    /// Legge un indice firmato da `key`. `last` è il numero dell'ultimo visto e `now` l'ora in secondi dal
    /// 1970.
    pub fn parse(data: &[u8], key: &PublicKey, last: u64, now: u64) -> Result<Self, Error> {
        let index = Self::parse_any(data, key)?;
        if index.number < last {
            return Err(Error::Old);
        }
        if index.expires <= now {
            return Err(Error::Expired);
        }
        Ok(index)
    }

    /// Come [`Self::parse`], anche se è scaduto. Serve a chi gestisce l'archivio.
    pub fn parse_any(data: &[u8], key: &PublicKey) -> Result<Self, Error> {
        let (magic, rest) = data.split_first_chunk().ok_or(Error::Format)?;
        let (signature, content) = rest.split_first_chunk().ok_or(Error::Format)?;
        if *magic != MAGIC {
            return Err(Error::Format);
        }
        if data.len() > MAX_LENGTH {
            return Err(Error::Content);
        }
        if !key.verify(&signed(content), signature) {
            return Err(Error::Signature);
        }
        Self::read(content).ok_or(Error::Content)
    }

    fn read(content: &[u8]) -> Option<Self> {
        let mut reader = Reader(content);
        let number = u64::from_le_bytes(reader.bytes()?);
        let expires = u64::from_le_bytes(reader.bytes()?);
        let [length] = reader.bytes()?;
        let name = reader.text(length.into())?.into();
        let mut entries = Vec::new();
        while !reader.0.is_empty() {
            let key = PublicKey(reader.bytes()?);
            let length = u64::from_le_bytes(reader.bytes()?);
            let path_length = u16::from_le_bytes(reader.bytes()?);
            let manifest_length = u32::from_le_bytes(reader.bytes()?);
            let path = reader.text(path_length.into())?;
            let text = reader.text(usize::try_from(manifest_length).ok()?)?;
            entries.push(Entry {
                manifest: Manifest::parse(text).ok()?,
                manifest_text: text.into(),
                key,
                length,
                path: path.into(),
            });
        }
        let index = Self {
            name,
            number,
            expires,
            entries,
        };
        index.is_valid().then_some(index)
    }

    fn is_valid(&self) -> bool {
        let is_sorted = self
            .entries
            .is_sorted_by(|one, other| one.place() < other.place());
        // Caratteri e modelli sono gli stessi per tutti: non possono dividere il nome con un'applicazione.
        let is_unique = self.entries.windows(2).all(|pair| {
            let is_data = |entry: &Entry| entry.manifest.kind != Kind::Application;
            pair[0].manifest.name != pair[1].manifest.name || !pair.iter().any(is_data)
        });
        is_sorted
            && is_unique
            && self.entries.iter().all(|entry| is_valid_path(&entry.path))
            && !self.name.chars().any(char::is_control)
    }

    /// Scrive e firma l'indice, dopo averne messo in ordine i pacchetti.
    pub fn build(&mut self, key: &SecretKey) -> Result<Vec<u8>, Error> {
        self.entries
            .sort_by(|one, other| one.place().cmp(&other.place()));
        let name_length = u8::try_from(self.name.len()).map_err(|_| Error::Content)?;
        let mut content = Vec::new();
        content.extend(self.number.to_le_bytes());
        content.extend(self.expires.to_le_bytes());
        content.push(name_length);
        content.extend(self.name.as_bytes());
        for entry in &self.entries {
            content.extend(entry.key.0);
            content.extend(entry.length.to_le_bytes());
            // Le lunghezze sono sotto i limiti di percorsi e manifesti, che `read` controlla qui sotto.
            content.extend((entry.path.len() as u16).to_le_bytes());
            content.extend((entry.manifest_text.len() as u32).to_le_bytes());
            content.extend(entry.path.as_bytes());
            content.extend(entry.manifest_text.as_bytes());
        }
        if Self::read(&content).as_ref() != Some(self)
            || MAGIC.len() + SIGNATURE + content.len() > MAX_LENGTH
        {
            return Err(Error::Content);
        }
        let mut data = Vec::from(MAGIC);
        data.extend(key.sign(&signed(&content)));
        data.extend(content);
        Ok(data)
    }

    /// Toglie ciò che non si può usare su un computer con questo processore. Va fatto prima di scegliere.
    #[must_use]
    pub fn for_processor(mut self, processor: Processor) -> Self {
        self.entries
            .retain(|entry| entry.manifest.runs_on(processor));
        self
    }

    /// Dopo [`Self::for_processor`], che lascia un solo pacchetto con ogni nome.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&Entry> {
        let position = self
            .entries
            .binary_search_by(|entry| entry.manifest.name.as_str().cmp(name));
        position.ok().map(|index| &self.entries[index])
    }
}

/// Ciò che si firma. L'inizio diverso impedisce di usare la firma di un pacchetto per un indice.
fn signed(content: &[u8]) -> Vec<u8> {
    [&MAGIC, content].concat()
}

/// Legge in ordine i campi di un indice.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (data, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*data)
    }

    fn text(&mut self, length: usize) -> Option<&'a str> {
        let (text, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        str::from_utf8(text).ok()
    }
}

#[cfg(test)]
mod tests;
